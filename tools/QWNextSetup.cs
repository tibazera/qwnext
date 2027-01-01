using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Win32;

// The installer: one dark card without a frame, pictures of the game at its left, what is asked and done at its right.
// The same program without its packages is uninstall.exe. See docs/modulos/instalador.md.
sealed class Setup : Form
{
    enum Phase { Welcome, Working, Done, Failed, Uninstall, Removing, Removed }
    sealed class Hit { public string Id; public RectangleF At; public Action Run; public float Glow; }

    const int W = 900, H = 540, ShowW = 380, X = 430;
    new const int Right = 860;
    static readonly Color Ground = Color.FromArgb(17, 17, 20), Foot = Color.FromArgb(9, 9, 10), Line = Color.FromArgb(42, 42, 51), Field = Color.FromArgb(8, 8, 10),
        White = Color.FromArgb(237, 237, 238), Text2 = Color.FromArgb(186, 186, 194), Dim = Color.FromArgb(133, 133, 144),
        Accent = Color.FromArgb(255, 59, 31), Hot = Color.FromArgb(255, 90, 60), Good = Color.FromArgb(52, 217, 119), Bad = Color.FromArgb(255, 80, 104);
    static readonly bool Portuguese = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "pt";
    static string T(string en, string pt) { return Portuguese ? pt : en; }

    readonly PrivateFontCollection fonts = new PrivateFontCollection();
    readonly FontFamily title, bold;
    readonly Dictionary<string, Font> made = new Dictionary<string, Font>();
    readonly List<Image> slides = new List<Image>();
    readonly string[,] words = {
        { T("REMASTERED", "REMASTERIZADO"), T("QUAKE, REDRAWN", "O QUAKE, REFEITO"), T("New textures, weapons and items, true to the originals. The old ones are one click away.", "Texturas, armas e itens novos, fiéis aos originais. Os antigos ficam a um clique.") },
        { T("YOURS", "DO SEU JEITO"), T("BRING YOUR CONFIG", "TRAGA SUA CONFIG"), T("Your ezQuake config works here: binds, HUD, colors and teamplay.", "Sua config do ezQuake funciona aqui: binds, HUD, cores e teamplay.") },
        { T("ONLINE", "ONLINE"), T("FIND A GAME", "ACHE UM JOGO"), T("Every server in one list, live games to watch, and the QWLeague ladder in the menu.", "Todos os servidores numa lista, jogos ao vivo para assistir e a QWLeague no menu.") } };
    readonly List<Hit> hits = new List<Hit>();
    readonly Dictionary<string, float> glows = new Dictionary<string, float>();
    readonly Timer clock = new Timer { Interval = 16 };
    readonly Stopwatch time = Stopwatch.StartNew();
    readonly float scale;
    readonly bool small;       // it is uninstall.exe
    Phase phase;
    string source = "", target, why = "", doing = "", hover = "", focus = "";
    int step;
    double done, shownDone, slideAt, last;
    int slide;
    bool desktop = true, menu = true, wipe, dragging;
    Point grabbed;
    TextBox sourceBox, targetBox;
    string seenSource, seenTarget, id1, room = "";  // what the first screen says of the two folders
    bool full, here;

    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr window, int what, ref int value, int size);
    [DllImport("shell32.dll")] static extern void SHChangeNotify(int what, int flags, IntPtr a, IntPtr b);

    [STAThread]
    static void Main(string[] args)
    {
        SetProcessDPIAware();
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        bool small = Assembly.GetExecutingAssembly().GetManifestResourceInfo("qwnext.zip") == null;
        string root = AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\');
        if (args.Length == 2 && args[0] == "/preview") { Application.Run(new Setup(false, "") { phase = (Phase)int.Parse(args[1]), step = 1, done = 0.37, why = T("Choose a new or empty folder for QWNext.", "Escolha uma pasta nova ou vazia para o QWNext."), doing = T("Copying the game", "Copiando o jogo") }); return; }
        if (small) {
            if (args.Length == 2 && args[0] == "/from") root = args[1];
            else {  // Windows does not delete a running program: a copy of it does the work
                string copy = Path.Combine(Path.GetTempPath(), "qwnext-uninstall-" + Guid.NewGuid().ToString("N") + ".exe");
                File.Copy(Application.ExecutablePath, copy);
                Process.Start(new ProcessStartInfo(copy, "/from \"" + root + "\"") { UseShellExecute = false, WorkingDirectory = Path.GetTempPath() });
                return;
            }
        }
        Application.Run(new Setup(small, root));
    }

    Setup(bool small, string root)
    {
        this.small = small;
        phase = small ? Phase.Uninstall : Phase.Welcome;
        target = small ? root : Path.Combine(Path.GetPathRoot(Environment.SystemDirectory), "QWNext");
        Text = small ? T("Uninstall QWNext", "Desinstalar o QWNext") : T("Install QWNext", "Instalar o QWNext");
        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.CenterScreen;
        DoubleBuffered = true;
        KeyPreview = true;
        BackColor = Ground;
        try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch (Exception) { }
        using (var g = CreateGraphics()) scale = g.DpiX / 96f;
        ClientSize = new Size((int)(W * scale), (int)(H * scale));
        title = LoadFont("black.ttf");
        bold = LoadFont("bold.ttf");
        for (int i = 1; i <= 3; i++) using (var s = Resource("slide" + i + ".jpg")) if (s != null) using (var raw = Image.FromStream(s)) {
            var fit = new Bitmap((int)(ShowW * scale), (int)(H * scale), PixelFormat.Format32bppPArgb);  // once, at the size it is shown
            using (var g = Graphics.FromImage(fit)) { g.InterpolationMode = InterpolationMode.HighQualityBicubic; g.DrawImage(raw, 0, 0, fit.Width, fit.Height); }
            slides.Add(fit);
        }
        if (!small) {
            source = FindQuake();
            try { using (var k = Registry.CurrentUser.OpenSubKey(Entry)) { var at = k == null ? null : k.GetValue("InstallLocation") as string; if (!String.IsNullOrEmpty(at) && HasGame(at)) target = at; } } catch (Exception) { }  // where it already is
            if (source.Length == 0 && Id1Of(target) != null) source = target;
        }
        if (!small) {
            sourceBox = Typed(source, s => source = s);
            targetBox = Typed(target, s => target = s);
            PlaceBoxes();
        }
        clock.Tick += delegate { Step(); };
        clock.Start();
    }

    protected override CreateParams CreateParams { get { var p = base.CreateParams; p.ClassStyle |= 0x20000; p.Style |= 0x20000; return p; } }  // a shadow; and it can be minimized
    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        int round = 2;
        try { DwmSetWindowAttribute(Handle, 33, ref round, 4); } catch (Exception) { }  // Windows 11 rounds it; others leave it square
    }
    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        if (phase == Phase.Working || phase == Phase.Removing) e.Cancel = true;
        base.OnFormClosing(e);
    }

    static Stream Resource(string name) { return Assembly.GetExecutingAssembly().GetManifestResourceStream(name); }
    FontFamily LoadFont(string name)
    {
        using (var s = Resource(name)) {
            if (s == null) return new FontFamily("Segoe UI");
            var bytes = new byte[s.Length];
            for (int at = 0, n; at < bytes.Length && (n = s.Read(bytes, at, bytes.Length - at)) > 0;) at += n;
            IntPtr memory = Marshal.AllocCoTaskMem(bytes.Length);  // GDI+ reads it for as long as the window lives
            Marshal.Copy(bytes, 0, memory, bytes.Length);
            int before = fonts.Families.Length;
            fonts.AddMemoryFont(memory, bytes.Length);
            foreach (var f in fonts.Families) if (f.Name.Contains("Black") == name.StartsWith("black")) return f;
            return fonts.Families[Math.Min(before, fonts.Families.Length - 1)];
        }
    }
    Font F(string kind, float size)  // t: titles, b: labels and buttons, s: sentences
    {
        string key = kind + size;
        Font f;
        if (made.TryGetValue(key, out f)) return f;
        FontFamily family = kind == "t" ? title : kind == "b" ? bold : new FontFamily("Segoe UI");
        var style = family.IsStyleAvailable(FontStyle.Regular) ? FontStyle.Regular : FontStyle.Bold;
        return made[key] = new Font(family, size, style, GraphicsUnit.Pixel);
    }

    // ---- drawing, in units of a 900 x 540 card ----
    static GraphicsPath Round(RectangleF r, float q)
    {
        var p = new GraphicsPath();
        p.AddArc(r.X, r.Y, q * 2, q * 2, 180, 90); p.AddArc(r.Right - q * 2, r.Y, q * 2, q * 2, 270, 90);
        p.AddArc(r.Right - q * 2, r.Bottom - q * 2, q * 2, q * 2, 0, 90); p.AddArc(r.X, r.Bottom - q * 2, q * 2, q * 2, 90, 90);
        p.CloseFigure();
        return p;
    }
    static void Fill(Graphics g, RectangleF r, Color c, float q = 0)
    {
        if (r.Width <= 0) return;
        using (var b = new SolidBrush(c)) if (q <= 0 || r.Width < q * 2) g.FillRectangle(b, r); else using (var p = Round(r, q)) g.FillPath(b, p);
    }
    static void Box(Graphics g, RectangleF r, Color c, float q) { using (var p = Round(r, q)) using (var pen = new Pen(c)) g.DrawPath(pen, p); }
    static Color Mix(Color a, Color b, float t) { return Color.FromArgb((int)(a.R + (b.R - a.R) * t), (int)(a.G + (b.G - a.G) * t), (int)(a.B + (b.B - a.B) * t)); }
    void Say(Graphics g, string s, string kind, float size, Color c, float x, float y, float width = 0, bool path = false)
    {
        using (var b = new SolidBrush(c)) using (var f = new StringFormat(StringFormat.GenericTypographic) { Trimming = path ? StringTrimming.EllipsisPath : StringTrimming.EllipsisWord }) {
            if (path) f.FormatFlags |= StringFormatFlags.NoWrap;
            if (width <= 0) g.DrawString(s, F(kind, size), b, x, y, f);
            else g.DrawString(s, F(kind, size), b, new RectangleF(x, y, width, path ? size * 1.7f : 200), f);
        }
    }
    float Wide(Graphics g, string s, string kind, float size) { return g.MeasureString(s, F(kind, size), 2000, StringFormat.GenericTypographic).Width; }
    void Spaced(Graphics g, string s, Color c, float x, float y, float size = 12)  // a small label in wide capitals
    {
        foreach (char k in s) { Say(g, k.ToString(), "b", size, c, x, y); x += (k == ' ' ? size * 0.3f : Wide(g, k.ToString(), "b", size)) + size * 0.2f; }
    }
    Hit Area(string id, float x, float y, float w, float h, Action run)
    {
        float glow; glows.TryGetValue(id, out glow);
        var a = new Hit { Id = id, At = new RectangleF(x, y, w, h), Run = run, Glow = glow };
        hits.Add(a);
        return a;
    }
    void Button(Graphics g, string id, string text, float right, float y, float w, bool main, Action run)
    {
        var a = Area(id, right - w, y, w, 44, run);
        var r = a.At;
        r.Inflate(a.Glow * 2, a.Glow * 1.2f);
        Fill(g, r, main ? Mix(Accent, Hot, a.Glow) : Mix(Color.FromArgb(32, 33, 39), Color.FromArgb(46, 47, 54), a.Glow), 7);
        if (focus == id) Box(g, r, White, 7);
        Say(g, text, "t", 20, White, r.X + (r.Width - Wide(g, text, "t", 20)) / 2, r.Y + r.Height / 2 - 14);
    }
    // A folder is typed or pasted in a real text box laid over the drawn field.
    TextBox Typed(string value, Action<string> typed)
    {
        var box = new TextBox { BorderStyle = BorderStyle.None, BackColor = Field, ForeColor = White, Font = F("s", 13.5f * scale), Text = value, TabStop = false, Visible = false, AutoCompleteMode = AutoCompleteMode.Suggest, AutoCompleteSource = AutoCompleteSource.FileSystemDirectories };
        box.TextChanged += delegate { typed(Plain(box.Text)); };
        box.GotFocus += delegate { focus = ""; };
        Controls.Add(box);
        return box;
    }
    static bool Whole(string folder) { return folder.Length > 2 && folder[1] == ':' && folder[2] == '\\'; }  // not half typed, nor a network one that may take long to answer
    static string Plain(string folder)  // as Explorer copies it ("C:\a b"), or with characters no path has
    {
        folder = folder.Trim().Trim('"').Trim();
        return folder.IndexOfAny(Path.GetInvalidPathChars()) >= 0 ? "" : folder;
    }
    void PlaceBoxes()
    {
        foreach (var box in new[] { sourceBox, targetBox }) {
            if (box == null) continue;
            string value = box == sourceBox ? source : target;
            if (Plain(box.Text) != value) box.Text = value;  // chosen with the button
            box.SetBounds((int)((X + 12) * scale), (int)(((box == sourceBox ? 180 : 262) + 29) * scale), (int)((Right - X - 110) * scale), box.PreferredHeight);
            if (box.Visible != (phase == Phase.Welcome)) box.Visible = phase == Phase.Welcome;
        }
    }
    void FolderRow(Graphics g, string id, string label, string note, Color noteColor, string value, float y, Action choose)
    {
        Spaced(g, label, Dim, X, y);
        Say(g, note, "s", 12, noteColor, Right - Wide(g, note, "s", 12), y - 1);
        var r = new RectangleF(X, y + 20, Right - X, 38);
        Fill(g, r, Field, 6); Box(g, r, Line, 6);
        string text = T("CHANGE", "TROCAR");
        var a = Area(id, r.Right - 84, r.Y + 5, 79, 28, choose);
        Fill(g, a.At, Mix(Color.FromArgb(32, 33, 39), Color.FromArgb(58, 58, 69), a.Glow), 5);
        if (focus == id) Box(g, a.At, White, 5);
        Say(g, text, "b", 14, White, a.At.X + (a.At.Width - Wide(g, text, "b", 14)) / 2, a.At.Y + 5);
    }
    void Check(Graphics g, string id, string text, bool on, float x, float y, Action flip)
    {
        float w = 28 + Wide(g, text, "s", 13.5f);
        var a = Area(id, x, y, w, 20, flip);
        var r = new RectangleF(x, y + 1, 17, 17);
        Fill(g, r, on ? Accent : Field, 4);
        Box(g, r, focus == id ? White : on ? Hot : Mix(Line, Dim, a.Glow), 4);
        if (on) using (var p = new Pen(White, 2)) g.DrawLines(p, new[] { new PointF(x + 4, y + 9.5f), new PointF(x + 7.5f, y + 13), new PointF(x + 13, y + 6) });
        Say(g, text, "s", 13.5f, Mix(Text2, White, a.Glow), x + 27, y);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.Clear(Ground);
        DrawShow(g);
        g.ScaleTransform(scale, scale);
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
        hits.Clear();
        DrawWords(g);
        Fill(g, new RectangleF(ShowW, 462, W - ShowW, H - 462), Foot);
        using (var p = new Pen(Line)) g.DrawLine(p, ShowW, 462, W, 462);

        var close = Area("close", W - 44, 8, 32, 28, Close);
        var hide = Area("hide", W - 78, 8, 32, 28, delegate { WindowState = FormWindowState.Minimized; });
        using (var p = new Pen(Mix(Dim, White, close.Glow), 1.6f)) { g.DrawLine(p, W - 33, 17, W - 23, 27); g.DrawLine(p, W - 23, 17, W - 33, 27); }
        using (var p = new Pen(Mix(Dim, White, hide.Glow), 1.6f)) g.DrawLine(p, W - 67, 22, W - 57, 22);

        string version = "QWNEXT " + Assembly.GetExecutingAssembly().GetName().Version.ToString(3);
        switch (phase) {
        case Phase.Welcome: {
            Head(g, version, T("INSTALL QWNEXT", "INSTALAR O QWNEXT"), T("Your Quake stays as it is: its files are copied, never changed.", "Seu Quake fica como está: os arquivos são copiados, nunca alterados."));
            if (source != seenSource) { seenSource = source; id1 = Whole(source) ? Id1Of(source) : null; full = id1 != null && File.Exists(Path.Combine(id1, "pak1.pak")); }  // once for each text, not in every frame
            if (target != seenTarget) { seenTarget = target; here = Whole(target) && HasGame(target); room = Whole(target) ? FreeText(target) : ""; }
            FolderRow(g, "source", T("YOUR QUAKE", "SEU QUAKE"), source.Length == 0 ? T("not found on its own", "não encontrado sozinho") : id1 == null ? T("no pak0.pak here", "sem pak0.pak aqui") : full ? T("full game found", "jogo completo encontrado") : T("shareware: no pak1.pak", "shareware: sem pak1.pak"),
                id1 == null ? (source.Length == 0 ? Dim : Bad) : full ? Good : Color.FromArgb(245, 180, 0), source, 180, delegate { Choose(ref source, false); });
            FolderRow(g, "target", T("INSTALL IN", "INSTALAR EM"), here ? T("QWNext is here: it will be updated", "o QWNext está aqui: será atualizado") : room, here ? Good : Dim, target, 262, delegate {
                if (Choose(ref target, true) && Directory.Exists(target) && Directory.GetFileSystemEntries(target).Length != 0 && !Ours(target)) target = Path.Combine(target, "QWNext");
            });
            Check(g, "desktop", T("Desktop shortcut", "Atalho na área de trabalho"), desktop, X, 350, delegate { desktop = !desktop; });
            Check(g, "menu", T("Start menu", "Menu Iniciar"), menu, X + 225, 350, delegate { menu = !menu; });
            Button(g, "go", T("INSTALL", "INSTALAR"), Right, 479, 150, true, Install);
            break;
        }
        case Phase.Working: case Phase.Removing: {
            bool off = phase == Phase.Removing;
            Head(g, version, off ? T("REMOVING QWNEXT", "REMOVENDO O QWNEXT") : T("INSTALLING QWNEXT", "INSTALANDO O QWNEXT"), off ? "" : T("Take a look around while it comes in.", "Dê uma olhada enquanto ele chega."));
            if (!off) {
                string[] steps = { T("Checking your Quake", "Conferindo o seu Quake"), T("Copying the game and its art", "Copiando o jogo e a arte"), T("Bringing your maps", "Trazendo os seus mapas") };
                for (int i = 0; i < 3; i++) Row(g, steps[i], i < step, i == step, 206 + i * 36);
            }
            Say(g, doing, "s", 12.5f, Text2, X, 478, 330, true);
            string percent = (int)(shownDone * 100) + "%";
            Say(g, percent, "t", 22, White, Right - Wide(g, percent, "t", 22), 473);
            Fill(g, new RectangleF(X, 510, Right - X, 6), Color.FromArgb(38, 38, 48), 3);
            Fill(g, new RectangleF(X, 510, (float)((Right - X) * shownDone), 6), Accent, 3);
            break;
        }
        case Phase.Done: case Phase.Removed: {
            bool off = phase == Phase.Removed;
            Fill(g, new RectangleF(X, 82, 46, 46), Color.FromArgb(18, 48, 31), 23);
            using (var p = new Pen(Good, 2.6f)) g.DrawLines(p, new[] { new PointF(X + 15, 106), new PointF(X + 21, 112), new PointF(X + 32, 99) });
            Head(g, version, off ? T("QWNEXT IS GONE", "O QWNEXT SAIU") : T("QWNEXT IS INSTALLED", "O QWNEXT ESTÁ INSTALADO"), off ? (why.Length > 0 ? why : T("Thanks for playing.", "Obrigado por jogar.")) : T("It keeps itself up to date from now on. Your ezQuake config comes in at Settings, My configs.", "Ele se atualiza sozinho daqui em diante. Sua config do ezQuake entra em Ajustes, Minhas configs.") + (why.Length > 0 ? "\n" + why : ""), 66);
            if (off) Button(g, "end", T("CLOSE", "FECHAR"), Right, 479, 150, true, Close);
            else { Button(g, "play", T("PLAY", "JOGAR"), Right, 479, 150, true, Play); Button(g, "end", T("CLOSE", "FECHAR"), Right - 162, 479, 110, false, Close); }
            break;
        }
        case Phase.Failed:
            Head(g, version, small ? T("IT COULD NOT BE REMOVED", "NÃO DEU PARA REMOVER") : T("THE INSTALL DID NOT FINISH", "A INSTALAÇÃO NÃO TERMINOU"), "");
            Say(g, why, "s", 14, Bad, X, 146, Right - X);
            Button(g, "again", T("TRY AGAIN", "TENTAR DE NOVO"), Right, 479, 170, true, delegate { phase = small ? Phase.Uninstall : Phase.Welcome; });
            break;
        case Phase.Uninstall:
            Head(g, version, T("UNINSTALL QWNEXT", "DESINSTALAR O QWNEXT"), T("This removes QWNext from this computer. Your other Quakes are not touched.", "Isto remove o QWNext deste computador. Seus outros Quakes não são tocados."));
            Spaced(g, T("INSTALLED IN", "INSTALADO EM"), Dim, X, 200);
            Fill(g, new RectangleF(X, 220, Right - X, 38), Field, 6); Box(g, new RectangleF(X, 220, Right - X, 38), Line, 6);
            Say(g, target, "s", 13.5f, White, X + 12, 229, Right - X - 24, true);
            Check(g, "wipe", T("Also delete my configs, demos, maps and screenshots", "Apagar também minhas configs, demos, mapas e capturas"), wipe, X, 280, delegate { wipe = !wipe; });
            Button(g, "remove", T("UNINSTALL", "DESINSTALAR"), Right, 479, 170, true, Remove);
            break;
        }
    }
    void Head(Graphics g, string label, string big, string below, float down = 0)
    {
        Spaced(g, label, Dim, X, 62 + down + (down > 0 ? 16 : 0));
        float size = 40;
        while (size > 26 && Wide(g, big, "t", size) > Right - X) size -= 1;
        Say(g, big, "t", size, White, X - 1, 78 + down + (down > 0 ? 16 : 0));
        if (below.Length > 0) Say(g, below, "s", 14, Text2, X, 134 + down + (down > 0 ? 16 : 0), Right - X);
    }
    void Row(Graphics g, string text, bool over, bool now, float y)
    {
        var r = new RectangleF(X, y, 18, 18);
        if (over) {
            Fill(g, r, Good, 9);
            using (var p = new Pen(Field, 2)) g.DrawLines(p, new[] { new PointF(X + 5, y + 9.5f), new PointF(X + 8, y + 12.5f), new PointF(X + 13, y + 6.5f) });
        } else using (var p = new Pen(now ? Accent : Line, 2)) if (now) g.DrawArc(p, r, (float)(time.Elapsed.TotalSeconds * 330 % 360), 250); else g.DrawEllipse(p, r);
        Say(g, text, "s", 14.5f, now ? White : over ? Text2 : Dim, X + 30, y - 1);
    }
    void DrawShow(Graphics g)  // in pixels: the pictures are ready at this size
    {
        int w = (int)(ShowW * scale), h = (int)(H * scale);
        if (slides.Count == 0) { using (var b = new SolidBrush(Field)) g.FillRectangle(b, 0, 0, w, h); return; }
        double t = time.Elapsed.TotalSeconds - slideAt;
        g.DrawImageUnscaled(slides[(slide + slides.Count - 1) % slides.Count], 0, 0);
        float a = slideAt == 0 ? 1 : (float)Math.Min(1, t / 0.5);
        using (var fade = new ImageAttributes()) {
            fade.SetColorMatrix(new ColorMatrix { Matrix33 = a });
            g.DrawImage(slides[slide], new Rectangle(0, 0, w, h), 0, 0, w, h, GraphicsUnit.Pixel, fade);
        }
        using (var b = new LinearGradientBrush(new Rectangle(0, h * 2 / 5 - 1, w, h * 3 / 5 + 2), Color.FromArgb(0, 8, 8, 10), Color.FromArgb(250, 8, 8, 10), 90f)) g.FillRectangle(b, 0, h * 2 / 5, w, h * 3 / 5 + 1);
        using (var b = new LinearGradientBrush(new Rectangle(0, -1, w, h / 5 + 2), Color.FromArgb(210, 8, 8, 10), Color.FromArgb(0, 8, 8, 10), 90f)) g.FillRectangle(b, 0, 0, w, h / 5);
    }
    void DrawWords(Graphics g)
    {
        if (slides.Count == 0) return;
        Say(g, "QW", "t", 27, Accent, 30, 22);
        Say(g, "NEXT", "t", 27, White, 30 + Wide(g, "QW", "t", 27), 22);
        double t = time.Elapsed.TotalSeconds - slideAt;
        float a = slideAt == 0 ? 1 : (float)Math.Min(1, t / 0.4), x = 30 + 14 * (1 - a) * (1 - a);
        Spaced(g, "0" + (slide + 1) + " · " + words[slide, 0], Color.FromArgb((int)(255 * a), Accent), x, 360);
        float size = 38;
        while (Wide(g, words[slide, 1], "t", size) > 320) size -= 1;
        Say(g, words[slide, 1], "t", size, Color.FromArgb((int)(255 * a), White), x, 378);
        Say(g, words[slide, 2], "s", 13.5f, Color.FromArgb((int)(255 * a), Text2), x, 430, 320);
        for (int i = 0; i < slides.Count; i++) {
            int to = i;
            var hit = Area("slide" + i, 30 + i * 58, 496, 52, 18, delegate { slide = to; slideAt = time.Elapsed.TotalSeconds; });
            Fill(g, new RectangleF(30 + i * 58, 504, 52, 3), Mix(Color.FromArgb(70, 70, 80), Dim, hit.Glow));
            Fill(g, new RectangleF(30 + i * 58, 504, i < slide ? 52 : i == slide ? (float)(52 * Math.Min(1, t / 6)) : 0, 3), Accent);
        }
    }

    void Step()  // one frame; nothing is drawn while it is out of sight
    {
        double now = time.Elapsed.TotalSeconds, dt = Math.Min(0.1, now - last);
        last = now;
        if (WindowState == FormWindowState.Minimized) return;
        PlaceBoxes();
        if (slides.Count > 0 && now - slideAt > 6) { slide = (slide + 1) % slides.Count; slideAt = now; }
        shownDone += (done - shownDone) * (1 - Math.Exp(-8 * dt));
        foreach (var h in hits) {
            float glow; glows.TryGetValue(h.Id, out glow);
            glows[h.Id] = glow + ((h.Id == hover ? 1 : 0) - glow) * (float)(1 - Math.Exp(-16 * dt));
        }
        Invalidate();
    }

    // ---- mouse and keyboard ----
    Hit At(Point p) { return hits.FindLast(h => h.At.Contains(p.X / scale, p.Y / scale)); }
    protected override void OnMouseMove(MouseEventArgs e)
    {
        if (dragging) { Location = new Point(Location.X + e.X - grabbed.X, Location.Y + e.Y - grabbed.Y); return; }
        var h = At(e.Location);
        hover = h == null ? "" : h.Id;
        Cursor = h == null ? Cursors.Default : Cursors.Hand;
    }
    protected override void OnMouseDown(MouseEventArgs e)
    {
        focus = "";
        ActiveControl = null;
        if (e.Button == MouseButtons.Left && At(e.Location) == null) { dragging = true; grabbed = e.Location; }
    }
    protected override void OnMouseUp(MouseEventArgs e)
    {
        if (dragging) { dragging = false; return; }
        var h = At(e.Location);
        if (e.Button == MouseButtons.Left && h != null) h.Run();
    }
    protected override void OnMouseLeave(EventArgs e) { hover = ""; }
    protected override bool ProcessCmdKey(ref Message m, Keys key)
    {
        var stops = hits.FindAll(h => h.Id != "close" && h.Id != "hide" && !h.Id.StartsWith("slide"));
        int at = stops.FindIndex(h => h.Id == focus);
        if (key == Keys.Escape) { Close(); return true; }
        if (stops.Count == 0) return base.ProcessCmdKey(ref m, key);
        if (key == Keys.Tab || key == (Keys.Tab | Keys.Shift)) { ActiveControl = null; focus = stops[key == Keys.Tab ? (at + 1) % stops.Count : (Math.Max(at, 0) + stops.Count - 1) % stops.Count].Id; return true; }
        if (key == Keys.Enter || (key == Keys.Space && at >= 0)) {
            var main = stops.Find(h => h.Id == "go" || h.Id == "play" || h.Id == "again") ?? (small && phase == Phase.Uninstall ? null : stops[stops.Count - 1]);  // Enter alone never uninstalls
            if (at >= 0) stops[at].Run(); else if (main != null) main.Run();
            return true;
        }
        return base.ProcessCmdKey(ref m, key);
    }
    bool Choose(ref string folder, bool make)
    {
        using (var d = new FolderBrowserDialog { Description = make ? T("Where should QWNext go?", "Onde o QWNext deve ficar?") : T("Your Quake: the folder that has id1", "Seu Quake: a pasta que tem id1"), ShowNewFolderButton = make }) {
            if (Directory.Exists(folder)) d.SelectedPath = folder;
            if (d.ShowDialog(this) != DialogResult.OK) return false;
            folder = d.SelectedPath;
            return true;
        }
    }

    // ---- finding a Quake ----
    static string Id1Of(string folder)
    {
        if (String.IsNullOrWhiteSpace(folder)) return null;
        try {
            string id1 = Path.Combine(folder, "id1");
            return File.Exists(Path.Combine(id1, "pak0.pak")) ? id1 : File.Exists(Path.Combine(folder, "pak0.pak")) ? folder : null;
        } catch (ArgumentException) { return null; }
    }
    static string FindQuake()  // the first full game among the usual places, or else the first shareware
    {
        var places = new List<string>();
        Action<RegistryKey, string, string> registered = (hive, key, value) => {
            try { using (var k = hive.OpenSubKey(key)) { var v = k == null ? null : k.GetValue(value) as string; if (!String.IsNullOrEmpty(v)) places.Add(v); } } catch (Exception) { }
        };
        registered(Registry.CurrentUser, @"Software\Classes\qw\shell\open\command", "");  // what opens qw:// links
        registered(Registry.CurrentUser, @"Software\Classes\ezquake.qw\shell\open\command", "");
        for (int i = 0; i < places.Count; i++) {
            string exe = places[i].StartsWith("\"") ? places[i].Split('"')[1] : places[i].Split(' ')[0];
            try { places[i] = Path.GetDirectoryName(exe) ?? ""; } catch (Exception) { places[i] = ""; }
        }
        int steam = places.Count;
        registered(Registry.CurrentUser, @"Software\Valve\Steam", "SteamPath");
        for (int i = steam; i < places.Count; i++) places[i] = Path.Combine(places[i].Replace('/', '\\'), @"steamapps\common\Quake");
        foreach (var drive in DriveInfo.GetDrives()) {
            if (drive.DriveType != DriveType.Fixed || !drive.IsReady) continue;
            foreach (string name in new[] { "nQuake", "ezQuake", "unezQuake", "Quake", "QuakeWorld", "QW", @"Games\nQuake", @"Games\ezQuake", @"Games\Quake", @"GOG Games\Quake", @"SteamLibrary\steamapps\common\Quake", @"Program Files (x86)\Steam\steamapps\common\Quake" })
                places.Add(Path.Combine(drive.Name, name));
        }
        string first = "";
        foreach (string p in places) {
            string id1 = Id1Of(p);
            if (id1 == null) continue;
            if (File.Exists(Path.Combine(id1, "pak1.pak"))) return p;
            if (first.Length == 0) first = p;
        }
        return first;
    }
    static long Free(string folder)
    {
        try { return new DriveInfo(Path.GetPathRoot(Path.GetFullPath(folder))).AvailableFreeSpace; } catch (Exception) { return -1; }
    }
    static string FreeText(string folder)
    {
        long free = Free(folder);
        return free < 0 ? "" : (free >> 30) + T(" GB free", " GB livres");
    }

    // ---- the work ----
    void Play()
    {
        try { Process.Start(new ProcessStartInfo(Path.Combine(target, "qwnext.exe")) { WorkingDirectory = target }); }
        catch (Exception ex) {  // 225 and 226: the antivirus stopped it
            var w = ex as System.ComponentModel.Win32Exception;
            why = w != null && (w.NativeErrorCode == 225 || w.NativeErrorCode == 226)
                ? T("The antivirus stopped qwnext.exe. Windows Security, Protection history, shows the name it gave: send it to us.", "O antivírus barrou o qwnext.exe. Em Segurança do Windows, Histórico de proteção, aparece o nome que ele deu: mande para nós.")
                : T("QWNext did not open: ", "O QWNext não abriu: ") + ex.Message;
            return;
        }
        Close();
    }
    async void Install()
    {
        phase = Phase.Working;
        step = 0; done = shownDone = 0; why = ""; focus = "";
        try {
            string from = source.Trim(), to = target.Trim();
            target = await Task.Run(() => CopyGame(from, to, (s, d, text) => { step = s; done = d; doing = text; }));  // read by the clock of the window: words and numbers only
            try { Register(target); } catch (Exception ex) { why = T("A shortcut could not be made: ", "Um atalho não pôde ser criado: ") + ex.Message; }
            done = 1;
            phase = Phase.Done;
        } catch (Exception ex) {
            why = ex.Message;
            phase = Phase.Failed;
        }
    }
    const string Entry = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\QWNext";
    static string DesktopLink { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "QWNext.lnk"); } }
    static string MenuLink { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "QWNext.lnk"); } }
    void Register(string root)
    {
        using (var k = Registry.CurrentUser.CreateSubKey(Entry)) {
            k.SetValue("DisplayName", "QWNext");
            k.SetValue("DisplayIcon", Path.Combine(root, "qwnext.exe"));
            k.SetValue("InstallLocation", root);
            k.SetValue("Publisher", "QWNext");
            k.SetValue("UninstallString", "\"" + Path.Combine(root, "uninstall.exe") + "\"");
            k.SetValue("NoModify", 1); k.SetValue("NoRepair", 1);
        }
        if (desktop && !File.Exists(DesktopLink)) Link(DesktopLink, root);
        if (menu && !File.Exists(MenuLink)) Link(MenuLink, root);
    }
    static void Link(string path, string root)
    {
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
        dynamic link = shell.CreateShortcut(path);
        link.TargetPath = Path.Combine(root, "qwnext.exe");
        link.WorkingDirectory = root;
        link.Save();
    }
    static bool LinksTo(string path, string root)
    {
        if (!File.Exists(path)) return false;
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
        return String.Equals((string)shell.CreateShortcut(path).TargetPath, Path.Combine(root, "qwnext.exe"), StringComparison.OrdinalIgnoreCase);
    }
    async void Remove()
    {
        phase = Phase.Removing;
        doing = T("Removing files", "Removendo arquivos"); done = shownDone = 0; why = "";
        try {
            string root = target; bool all = wipe;
            await Task.Run(() => RemoveGame(root, all, d => done = d));
            foreach (string link in new[] { DesktopLink, MenuLink }) if (LinksTo(link, root)) File.Delete(link);
            using (var k = Registry.CurrentUser.OpenSubKey(Entry))
                if (k != null && String.Equals(k.GetValue("InstallLocation") as string, root, StringComparison.OrdinalIgnoreCase)) Registry.CurrentUser.DeleteSubKey(Entry, false);
            SHChangeNotify(0x08000000, 0, IntPtr.Zero, IntPtr.Zero);
            if (Directory.Exists(root)) why = T("Your configs, demos and maps are still in ", "Suas configs, demos e mapas continuam em ") + root;
            done = 1;
            phase = Phase.Removed;
        } catch (Exception ex) { why = ex.Message; phase = Phase.Failed; }
    }

    const string Marker = "qwnext\\installed.txt";
    const string Shared = "*shared";  // first line of the marker when the folder had files before: then it is never deleted whole
    static bool HasGame(string root) { return File.Exists(Path.Combine(root, "qwnext.exe")) || Directory.Exists(Path.Combine(root, "qwnext")); }  // the folder alone is what uninstalling leaves: configs, demos
    static bool Ours(string root) { return HasGame(root) || Path.GetFileName(root.TrimEnd('\\')).Equals("qwnext", StringComparison.OrdinalIgnoreCase); }
    static void CheckClosed(string root)
    {
        try { using (File.Open(Path.Combine(root, "qwnext.exe"), FileMode.Open, FileAccess.ReadWrite, FileShare.None)) { } }
        catch (FileNotFoundException) { }
        catch (IOException) { throw new IOException(T("QWNext is open. Close it and try again.", "O QWNext está aberto. Feche-o e tente de novo.")); }
    }
    // Puts what was prepared in `stage` into a folder that is in use. Of the files already there only the program's own are
    // replaced: PAKs, maps and the answer about the art stay. If one fails, all go back to what they were.
    static void Merge(string stage, string root)
    {
        bool had = HasGame(root);
        string marker = Path.Combine(root, Marker), old = stage + ".old";
        var listed = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        if (File.Exists(marker)) listed.UnionWith(File.ReadAllLines(marker)); else listed.Add(Shared);
        var placed = new List<string>();
        try {
            foreach (string file in Directory.GetFiles(stage, "*", SearchOption.AllDirectories)) {
                string name = file.Substring(stage.Length + 1), dest = Path.Combine(root, name), low = name.ToLowerInvariant();
                if (File.Exists(dest)) {
                    if (!had || low.StartsWith("id1\\") || low.StartsWith("qw\\") || low == "qwnext\\art-download.txt") continue;
                    Directory.CreateDirectory(Path.GetDirectoryName(Path.Combine(old, name)));
                    File.Move(dest, Path.Combine(old, name));
                }
                placed.Add(name);
                Directory.CreateDirectory(Path.GetDirectoryName(dest));
                File.Move(file, dest);
                listed.Add(name);
            }
            var lines = new List<string>(listed);
            if (lines.Remove(Shared)) lines.Insert(0, Shared);
            File.WriteAllLines(marker + ".new", lines);
            File.Delete(marker);
            File.Move(marker + ".new", marker);
        } catch (Exception) {
            foreach (string name in placed) {
                string dest = Path.Combine(root, name), before = Path.Combine(old, name);
                if (File.Exists(dest)) File.Delete(dest);
                if (File.Exists(before)) File.Move(before, dest);
            }
            if (Directory.Exists(old)) Directory.Delete(old, true);
            throw;
        }
        try { if (Directory.Exists(old)) Directory.Delete(old, true); } catch (Exception) { }  // it is installed: a leftover is no failure
    }
    // Only a folder that this installer made has the marker: the list of the files it put there. With `all` the whole folder
    // goes; without, only the listed files, so what the player added or saved stays.
    public static void RemoveGame(string root, bool all, Action<double> tell)
    {
        root = Path.GetFullPath(root).TrimEnd('\\');
        string marker = Path.Combine(root, Marker);
        if (Path.GetDirectoryName(root) == null || !File.Exists(marker) || !File.Exists(Path.Combine(root, "uninstall.exe")))
            throw new IOException(T("This folder was not made by the QWNext installer, so nothing was deleted: ", "Esta pasta não foi criada pelo instalador do QWNext, então nada foi apagado: ") + root);
        CheckClosed(root);
        var files = new List<string>(File.ReadAllLines(marker));
        bool shared = files.Remove(Shared);
        for (int i = 0; i < files.Count; i++) {
            string path = Path.GetFullPath(Path.Combine(root, files[i]));
            if (path.StartsWith(root + "\\", StringComparison.OrdinalIgnoreCase) && File.Exists(path)) File.Delete(path);
            tell((double)i / files.Count);
        }
        if (all && !shared) { Directory.Delete(root, true); return; }
        File.Delete(marker);
        if (all) Directory.Delete(Path.Combine(root, "qwnext"), true);
        var folders = new List<string>(Directory.GetDirectories(root, "*", SearchOption.AllDirectories));
        folders.Sort((a, b) => b.Length - a.Length);
        folders.Add(root);
        foreach (string d in folders) if (Directory.GetFileSystemEntries(d).Length == 0) Directory.Delete(d);
    }

    static void CheckPak(string path)
    {
        using (var file = new BinaryReader(File.OpenRead(path))) {
            if (file.BaseStream.Length < 12 || file.ReadUInt32() != 0x4b434150)
                throw new InvalidDataException(T("Not a valid PAK file: ", "Arquivo PAK inválido: ") + path);
            uint offset = file.ReadUInt32(), length = file.ReadUInt32();
            if (length == 0 || length % 64 != 0 || (long)offset + length > file.BaseStream.Length)
                throw new InvalidDataException(T("This PAK file is cut short: ", "Arquivo PAK incompleto: ") + path);
        }
    }

    public static string CopyGame(string source, string target, Action<int, double, string> tell)
    {
        tell(0, 0, T("Checking your Quake", "Conferindo o seu Quake"));
        if (String.IsNullOrWhiteSpace(source) || String.IsNullOrWhiteSpace(target))
            throw new IOException(T("Choose your Quake folder and where to install.", "Escolha a pasta do Quake e o destino."));
        if (!Path.IsPathRooted(source) || !Path.IsPathRooted(target.Trim()))
            throw new IOException(T("Write the whole path, such as C:\\QWNext.", "Escreva o caminho completo, como C:\\QWNext."));
        string id1 = Path.Combine(source, "id1");
        if (!Directory.Exists(id1)) id1 = source;
        string first = Path.Combine(id1, "pak0.pak");
        if (!File.Exists(first)) throw new IOException(T("Choose the folder that has id1\\pak0.pak, or id1 itself.", "Escolha a pasta que contém id1\\pak0.pak ou a própria pasta id1."));
        CheckPak(first);
        string second = Path.Combine(id1, "pak1.pak");
        if (File.Exists(second)) CheckPak(second);

        string root = Path.GetFullPath(target).TrimEnd(Path.DirectorySeparatorChar);
        bool used = Directory.Exists(root) && Directory.GetFileSystemEntries(root).Length != 0;
        if (Path.GetDirectoryName(root) == null || File.Exists(root) || (used && !Ours(root)))
            throw new IOException(T("This folder has other files. Choose a new one, an empty one, or the one where QWNext is.", "Esta pasta tem outros arquivos. Escolha uma nova, uma vazia ou a pasta onde o QWNext está."));
        if (used) CheckClosed(root);
        foreach (var no in new[] { Environment.SpecialFolder.ProgramFiles, Environment.SpecialFolder.ProgramFilesX86, Environment.SpecialFolder.Windows })
            if ((root + "\\").StartsWith(Environment.GetFolderPath(no) + "\\", StringComparison.OrdinalIgnoreCase))
                throw new IOException(T("Windows does not let a game write in this folder, and QWNext keeps its configs and updates beside itself. Choose another, such as C:\\QWNext.", "O Windows não deixa um jogo gravar nesta pasta, e o QWNext guarda configs e atualizações junto dele. Escolha outra, como C:\\QWNext."));
        long needs = new FileInfo(first).Length + (File.Exists(second) ? new FileInfo(second).Length : 0) + (64L << 20);
        using (var game = Resource("qwnext.zip")) using (var pictures = Resource("qwnext-arte.zip")) needs += game.Length * 2 + pictures.Length;  // ponytail: the maps are not counted; a full disk still ends in a clear failure and leaves nothing behind
        long free = Free(root);
        if (free >= 0 && free < needs) throw new IOException(String.Format(T("Not enough room: QWNext needs about {0} MB there and {1} MB are free.", "Falta espaço: o QWNext precisa de cerca de {0} MB ali e há {1} MB livres."), needs >> 20, free >> 20));
        string stage = root + ".setup-" + Guid.NewGuid().ToString("N");
        Directory.CreateDirectory(stage);
        try {
            using (var payload = Assembly.GetExecutingAssembly().GetManifestResourceStream("qwnext.zip"))
            using (var zip = new ZipArchive(payload, ZipArchiveMode.Read)) {
                int unpacked = 0;
                foreach (var entry in zip.Entries) {
                    tell(1, 0.05 + 0.4 * unpacked++ / zip.Entries.Count, T("Copying the game", "Copiando o jogo"));
                    const string prefix = "qwnext-win64/";
                    if (!entry.FullName.StartsWith(prefix, StringComparison.Ordinal)) throw new InvalidDataException(T("The package is damaged. Download the installer again.", "O pacote está danificado. Baixe o instalador de novo."));
                    string name = entry.FullName.Substring(prefix.Length);
                    if (name.Length == 0) continue;
                    string dest = Path.GetFullPath(Path.Combine(stage, name));
                    if (!dest.StartsWith(stage + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase))
                        throw new InvalidDataException(T("The package is damaged. Download the installer again.", "O pacote está danificado. Baixe o instalador de novo."));
                    if (entry.Name.Length == 0) Directory.CreateDirectory(dest);
                    else {
                        Directory.CreateDirectory(Path.GetDirectoryName(dest));
                        entry.ExtractToFile(dest);
                    }
                }
            }
            if (!File.Exists(Path.Combine(stage, "qwnext.exe")) || !File.Exists(Path.Combine(stage, "qwnext", "ui", "rml", "menu.rml")))
                throw new InvalidDataException(T("The package is incomplete. Download the installer again.", "O pacote está incompleto. Baixe o instalador de novo."));
            string art = Path.Combine(stage, "qwnext", "arte-v2");
            Directory.CreateDirectory(art);
            using (var embedded = Assembly.GetExecutingAssembly().GetManifestResourceStream("qwnext-arte.zip"))
            using (var file = File.Create(Path.Combine(art, "qwnext-arte.zip"))) {
                if (embedded == null) throw new InvalidDataException(T("The package is incomplete. Download the installer again.", "O pacote está incompleto. Baixe o instalador de novo."));
                var part = new byte[1 << 20];
                long got = 0;
                for (int n; (n = embedded.Read(part, 0, part.Length)) > 0;) {
                    file.Write(part, 0, n);
                    got += n;
                    tell(1, 0.45 + 0.35 * got / embedded.Length, T("Copying the art: ", "Copiando a arte: ") + (got >> 20) + " / " + (embedded.Length >> 20) + " MB");
                }
            }
            string data = Path.Combine(stage, "id1");
            Directory.CreateDirectory(data);
            File.Copy(first, Path.Combine(data, "pak0.pak"));
            if (File.Exists(second)) File.Copy(second, Path.Combine(data, "pak1.pak"));
            var ours = new List<string>();  // what uninstalling takes away
            tell(2, 0.8, T("Looking for maps", "Procurando mapas"));
            if (!Path.GetFullPath(source).TrimEnd('\\').Equals(root, StringComparison.OrdinalIgnoreCase)) ImportMaps(Path.GetFileName(id1).Equals("id1", StringComparison.OrdinalIgnoreCase) ? Path.GetDirectoryName(Path.GetFullPath(id1)) : source, stage, n => tell(2, 0.8 + 0.19 * n / (n + 200.0), n + T(" map files", " arquivos de mapas")));
            File.WriteAllText(Path.Combine(stage, "qwnext", "art-download.txt"), "download\n");
            using (var small = Resource("uninstall.exe")) if (small != null) using (var file = File.Create(Path.Combine(stage, "uninstall.exe"))) small.CopyTo(file);
            foreach (string f in Directory.GetFiles(stage, "*", SearchOption.AllDirectories)) ours.Add(f.Substring(stage.Length + 1));
            File.WriteAllLines(Path.Combine(stage, Marker), ours);
            if (used) { File.Delete(Path.Combine(stage, Marker)); Merge(stage, root); return root; }
            if (Directory.Exists(root)) Directory.Delete(root, false);
            Directory.Move(stage, root);
            return root;
        } finally {
            if (Directory.Exists(stage)) Directory.Delete(stage, true);
        }
    }

    public static int ImportMaps(string source, string target, Action<int> tell = null)
    {
        int count = 0;
        foreach (string game in new[] { "", "id1", "qw", "ezquake", "ktx", "qwnext", "qwnext-ktx" }) {
            string folder = Path.Combine(source, game);
            if (!Directory.Exists(folder)) continue;
            Action<string, Stream, long> copy = (name, input, size) => {
                name = name.Replace('\\', '/').ToLowerInvariant();
                string ext = Path.GetExtension(name);
                if (!(name.StartsWith("maps/") && (ext == ".bsp" || ext == ".lit" || ext == ".ent" || ext == ".vis")) && !(name.StartsWith("locs/") && ext == ".loc")) return;
                if (name.Contains("..") || name.Contains(":") || size < 0 || size > 256L * 1024 * 1024) throw new InvalidDataException(T("This map has a bad name or size: ", "Mapa inválido: ") + name);
                string dest = Path.Combine(target, "qw", name.Replace('/', Path.DirectorySeparatorChar));
                Directory.CreateDirectory(Path.GetDirectoryName(dest));
                using (var output = File.Create(dest)) {
                    byte[] buffer = new byte[65536];
                    while (size > 0) {
                        int n = input.Read(buffer, 0, (int)Math.Min(size, buffer.Length));
                        if (n <= 0) throw new EndOfStreamException(T("This map is cut short: ", "Mapa incompleto: ") + name);
                        output.Write(buffer, 0, n); size -= n;
                    }
                }
                count++;
                if (tell != null) tell(count);
            };
            var archives = Directory.GetFiles(folder);
            Array.Sort(archives, StringComparer.OrdinalIgnoreCase);
            foreach (string archive in archives) {
                if (Path.GetExtension(archive).Equals(".pak", StringComparison.OrdinalIgnoreCase)) {
                    CheckPak(archive);
                    using (var file = new BinaryReader(File.OpenRead(archive))) {
                        file.ReadUInt32(); uint at = file.ReadUInt32(), size = file.ReadUInt32();
                        for (uint i = 0; i < size / 64; i++) {
                            file.BaseStream.Position = at + i * 64;
                            string name = System.Text.Encoding.ASCII.GetString(file.ReadBytes(56)).Split('\0')[0];
                            uint offset = file.ReadUInt32(), length = file.ReadUInt32();
                            if ((long)offset + length > file.BaseStream.Length) throw new InvalidDataException(T("This PAK file is cut short: ", "Arquivo PAK incompleto: ") + archive);
                            file.BaseStream.Position = offset; copy(name, file.BaseStream, length);
                        }
                    }
                } else if (Path.GetExtension(archive).Equals(".pk3", StringComparison.OrdinalIgnoreCase)) {
                    using (var zip = ZipFile.OpenRead(archive))
                        foreach (var entry in zip.Entries) using (var input = entry.Open()) copy(entry.FullName, input, entry.Length);
                }
            }
            foreach (string sub in new[] { "maps", "locs" }) {
                string dir = Path.Combine(folder, sub);
                if (!Directory.Exists(dir)) continue;
                foreach (string file in Directory.GetFiles(dir, "*", SearchOption.AllDirectories))
                    using (var input = File.OpenRead(file)) copy(sub + "/" + file.Substring(dir.Length + 1).Replace('\\', '/'), input, input.Length);
            }
        }
        return count;
    }
}
