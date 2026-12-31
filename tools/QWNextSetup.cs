using System;
using System.Drawing;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Threading.Tasks;
using System.Windows.Forms;

sealed class Setup : Form
{
    readonly TextBox source = new TextBox();
    readonly TextBox target = new TextBox();
    readonly Button install = new Button();
    readonly CheckBox shortcut = new CheckBox();
    readonly Label status = new Label();
    bool busy;

    [STAThread]
    static void Main()
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        Application.Run(new Setup());
    }

    Setup()
    {
        Text = "Instalar QWNext";
        Font = new Font("Segoe UI", 10);
        ClientSize = new Size(600, 325);
        StartPosition = FormStartPosition.CenterScreen;
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        Controls.Add(new Label { Text = "QWNext", Font = new Font("Segoe UI", 21, FontStyle.Bold), Bounds = new Rectangle(20, 10, 550, 45) });
        Controls.Add(new Label { Text = "Escolha a pasta do Quake. O instalador copia os PAKs originais e seus mapas, inclusive de PAK/PK3, para uma instalação limpa.", Bounds = new Rectangle(24, 56, 550, 43) });
        AddFolder("Pasta do Quake", source, 105);
        AddFolder("Destino do QWNext (pasta nova ou vazia)", target, 174);
        target.Text = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "QWNext");
        shortcut.Text = "Criar atalho na área de trabalho";
        shortcut.Checked = true;
        shortcut.Bounds = new Rectangle(24, 242, 370, 26);
        Controls.Add(shortcut);
        status.Bounds = new Rectangle(24, 279, 390, 37);
        Controls.Add(status);
        install.Text = "Instalar";
        install.Bounds = new Rectangle(430, 272, 146, 37);
        install.Click += Install;
        Controls.Add(install);
        AcceptButton = install;
    }

    void AddFolder(string title, TextBox field, int top)
    {
        Controls.Add(new Label { Text = title, Bounds = new Rectangle(24, top, 550, 22) });
        field.Bounds = new Rectangle(24, top + 23, 431, 30);
        Controls.Add(field);
        var choose = new Button { Text = "Procurar…", Bounds = new Rectangle(463, top + 21, 113, 30) };
        choose.Click += delegate {
            using (var dialog = new FolderBrowserDialog { Description = title, ShowNewFolderButton = field == target }) {
                if (Directory.Exists(field.Text)) dialog.SelectedPath = field.Text;
                if (dialog.ShowDialog(this) == DialogResult.OK) field.Text = dialog.SelectedPath;
            }
        };
        Controls.Add(choose);
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        if (busy) e.Cancel = true;
        base.OnFormClosing(e);
    }

    async void Install(object sender, EventArgs e)
    {
        if (busy) return;
        busy = true;
        foreach (Control control in Controls) control.Enabled = false;
        status.Text = "Copiando arquivos…";
        try {
            string from = source.Text.Trim(), to = target.Text.Trim();
            string root = await Task.Run(() => CopyGame(from, to));
            string exe = Path.Combine(root, "qwnext.exe");
            if (shortcut.Checked) {
                try {
                    var shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
                    var desktop = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
                    var link = Path.Combine(desktop, "QWNext.lnk");
                    if (!File.Exists(link)) {
                        dynamic shortcutFile = ((dynamic)shell).CreateShortcut(link);
                        shortcutFile.TargetPath = exe;
                        shortcutFile.WorkingDirectory = root;
                        shortcutFile.Save();
                    }
                } catch (Exception ex) {
                    MessageBox.Show(this, "Jogo instalado. Falha ao criar o atalho. " + ex.Message);
                }
            }
            busy = false;
            if (MessageBox.Show(this, "Instalação concluída. Abrir o QWNext agora?", Text, MessageBoxButtons.YesNo) == DialogResult.Yes)
                System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(exe) { WorkingDirectory = root });
            Close();
        } catch (Exception ex) {
            busy = false;
            status.Text = "";
            foreach (Control control in Controls) control.Enabled = true;
            MessageBox.Show(this, ex.Message, Text, MessageBoxButtons.OK, MessageBoxIcon.Warning);
        }
    }

    static void CheckPak(string path)
    {
        using (var file = new BinaryReader(File.OpenRead(path))) {
            if (file.BaseStream.Length < 12 || file.ReadUInt32() != 0x4b434150)
                throw new InvalidDataException("Arquivo PAK inválido. " + path);
            uint offset = file.ReadUInt32(), length = file.ReadUInt32();
            if (length == 0 || length % 64 != 0 || (long)offset + length > file.BaseStream.Length)
                throw new InvalidDataException("Arquivo PAK incompleto. " + path);
        }
    }

    public static string CopyGame(string source, string target)
    {
        if (String.IsNullOrWhiteSpace(source) || String.IsNullOrWhiteSpace(target))
            throw new IOException("Escolha a pasta do Quake e o destino.");
        string id1 = Path.Combine(source, "id1");
        if (!Directory.Exists(id1)) id1 = source;
        string first = Path.Combine(id1, "pak0.pak");
        if (!File.Exists(first)) throw new IOException(@"Escolha a pasta que contém id1\pak0.pak ou a própria pasta id1.");
        CheckPak(first);
        string second = Path.Combine(id1, "pak1.pak");
        if (File.Exists(second)) CheckPak(second);

        string root = Path.GetFullPath(target).TrimEnd(Path.DirectorySeparatorChar);
        if (Path.GetDirectoryName(root) == null || File.Exists(root) ||
            (Directory.Exists(root) && Directory.GetFileSystemEntries(root).Length != 0))
            throw new IOException("Escolha uma pasta nova ou vazia para instalar o QWNext.");
        string stage = root + ".setup-" + Guid.NewGuid().ToString("N");
        Directory.CreateDirectory(stage);
        try {
            using (var payload = Assembly.GetExecutingAssembly().GetManifestResourceStream("qwnext.zip"))
            using (var zip = new ZipArchive(payload, ZipArchiveMode.Read)) {
                foreach (var entry in zip.Entries) {
                    const string prefix = "qwnext-win64/";
                    if (!entry.FullName.StartsWith(prefix, StringComparison.Ordinal)) throw new InvalidDataException("Pacote inválido.");
                    string name = entry.FullName.Substring(prefix.Length);
                    if (name.Length == 0) continue;
                    string dest = Path.GetFullPath(Path.Combine(stage, name));
                    if (!dest.StartsWith(stage + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase))
                        throw new InvalidDataException("Caminho inválido no pacote.");
                    if (entry.Name.Length == 0) Directory.CreateDirectory(dest);
                    else {
                        Directory.CreateDirectory(Path.GetDirectoryName(dest));
                        entry.ExtractToFile(dest);
                    }
                }
            }
            if (!File.Exists(Path.Combine(stage, "qwnext.exe")) || !File.Exists(Path.Combine(stage, "qwnext", "ui", "rml", "menu.rml")))
                throw new InvalidDataException("Pacote do cliente incompleto.");
            string art = Path.Combine(stage, "qwnext", "arte-v2");
            Directory.CreateDirectory(art);
            using (var embedded = Assembly.GetExecutingAssembly().GetManifestResourceStream("qwnext-arte.zip"))
            using (var file = File.Create(Path.Combine(art, "qwnext-arte.zip"))) {
                if (embedded == null) throw new InvalidDataException("Pacote de arte ausente.");
                embedded.CopyTo(file);
            }
            string data = Path.Combine(stage, "id1");
            Directory.CreateDirectory(data);
            File.Copy(first, Path.Combine(data, "pak0.pak"));
            if (File.Exists(second)) File.Copy(second, Path.Combine(data, "pak1.pak"));
            ImportMaps(Path.GetFileName(id1).Equals("id1", StringComparison.OrdinalIgnoreCase) ? Path.GetDirectoryName(Path.GetFullPath(id1)) : source, stage);
            File.WriteAllText(Path.Combine(stage, "qwnext", "art-download.txt"), "download\n");
            if (Directory.Exists(root)) Directory.Delete(root, false);
            Directory.Move(stage, root);
            return root;
        } finally {
            if (Directory.Exists(stage)) Directory.Delete(stage, true);
        }
    }

    public static int ImportMaps(string source, string target)
    {
        int count = 0;
        foreach (string game in new[] { "", "id1", "qw", "ezquake", "ktx", "qwnext", "qwnext-ktx" }) {
            string folder = Path.Combine(source, game);
            if (!Directory.Exists(folder)) continue;
            Action<string, Stream, long> copy = (name, input, size) => {
                name = name.Replace('\\', '/').ToLowerInvariant();
                string ext = Path.GetExtension(name);
                if (!(name.StartsWith("maps/") && (ext == ".bsp" || ext == ".lit" || ext == ".ent" || ext == ".vis")) && !(name.StartsWith("locs/") && ext == ".loc")) return;
                if (name.Contains("..") || name.Contains(":") || size < 0 || size > 256L * 1024 * 1024) throw new InvalidDataException("Mapa inválido: " + name);
                string dest = Path.Combine(target, "qw", name.Replace('/', Path.DirectorySeparatorChar));
                Directory.CreateDirectory(Path.GetDirectoryName(dest));
                using (var output = File.Create(dest)) {
                    byte[] buffer = new byte[65536];
                    while (size > 0) {
                        int n = input.Read(buffer, 0, (int)Math.Min(size, buffer.Length));
                        if (n <= 0) throw new EndOfStreamException("Mapa incompleto: " + name);
                        output.Write(buffer, 0, n); size -= n;
                    }
                }
                count++;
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
                            if ((long)offset + length > file.BaseStream.Length) throw new InvalidDataException("PAK incompleto: " + archive);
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
