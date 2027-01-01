using System;
using System.IO;
using System.IO.Compression;
using System.Reflection;
class TestInstallerMaps {
    static void Check(bool ok) { if (!ok) throw new Exception("map import check failed"); }
    // A whole install and both ways of removing it. Needs the resources qwnext.zip, qwnext-arte.zip and uninstall.exe: tests/test_installer.ps1.
    static void WholeGame(string root) {
        if (Assembly.GetExecutingAssembly().GetManifestResourceInfo("qwnext.zip") == null) return;
        string quake=Path.Combine(root,"quake"), to=Path.Combine(root,"new");
        Directory.CreateDirectory(Path.Combine(quake,"id1"));
        using(var w=new BinaryWriter(File.Create(Path.Combine(quake,"id1/pak0.pak")))) { w.Write(new byte[]{80,65,67,75});w.Write(12);w.Write(64);w.Write(new byte[64]); }
        double last=0; int step=0;
        Action<int,double,string> tell=(s,d,t)=>{ Check(s>=step && d>=last && d<=1 && t.Length>0); step=s; last=d; };
        for (int all=0; all<2; all++) {
            last=0; step=0;
            Check(Setup.CopyGame(quake,to,tell)==to && step==2 && File.Exists(Path.Combine(to,"uninstall.exe")) && File.Exists(Path.Combine(to,"id1/pak0.pak")));
            string exe=Path.Combine(to,"qwnext.exe"), cfg=Path.Combine(to,"qwnext/player.cfg"), pak=Path.Combine(to,"id1/pak0.pak"), menu=Path.Combine(to,"qwnext/ui/rml/menu.rml");
            long size=new FileInfo(exe).Length;
            File.WriteAllText(exe,"an old program"); File.WriteAllText(cfg,"cfg"); File.AppendAllText(pak,"mine"); long paks=new FileInfo(pak).Length; File.Delete(menu);
            bool again=false; using(File.OpenRead(exe)) { try { Setup.CopyGame(quake,to,(s,d,t)=>{}); } catch(IOException) { again=true; } } Check(again && File.ReadAllText(exe)=="an old program");
            using(File.Open(Path.Combine(to,"uninstall.exe"),FileMode.Open,FileAccess.Read,FileShare.None)) { again=false; try { Setup.CopyGame(quake,to,(s,d,t)=>{}); } catch(IOException) { again=true; } }
            Check(again && File.ReadAllText(exe)=="an old program" && !File.Exists(menu) && File.Exists(Path.Combine(to,"qwnext/installed.txt")));  // one file would not go: all as before
            Check(Setup.CopyGame(all==0?quake:to,to,(s,d,t)=>{})==to && new FileInfo(exe).Length==size && File.Exists(menu) && File.ReadAllText(cfg)=="cfg" && new FileInfo(pak).Length==paks);
            File.Delete(cfg); Check(Directory.GetDirectories(root,"new.setup-*").Length==0);
            string mine=Path.Combine(to,"qwnext/mine.cfg"); File.WriteAllText(mine,"mine");
            using(File.OpenRead(Path.Combine(to,"qwnext.exe"))) { bool open=false; try { Setup.RemoveGame(to,all==1,d=>{}); } catch(IOException) { open=true; } Check(open && File.Exists(mine)); }
            Setup.RemoveGame(to,all==1,d=>{});
            if (all==1) Check(!Directory.Exists(to));
            else { Check(File.ReadAllText(mine)=="mine" && Directory.GetFileSystemEntries(to,"*",SearchOption.AllDirectories).Length==2);
                // what uninstalling left takes a new install, and then not even "delete everything" takes what was not ours
                string other1=Path.Combine(to,"photo.txt"); File.WriteAllText(other1,"photo");
                Setup.CopyGame(quake,to,(s,d,t)=>{}); Check(File.Exists(exe) && File.ReadAllText(mine)=="mine");
                Setup.RemoveGame(to,true,d=>{}); Check(File.ReadAllText(other1)=="photo" && Directory.GetFileSystemEntries(to).Length==1); Directory.Delete(to,true); }
        }
        string named=Path.Combine(root,"QWNext"); Directory.CreateDirectory(named); File.WriteAllText(Path.Combine(named,"qwnext.txt"),"x");
        Setup.CopyGame(quake,named,(s,d,t)=>{}); Check(File.Exists(Path.Combine(named,"qwnext.exe")) && File.Exists(Path.Combine(named,"qwnext.txt")));
        string foreign=Path.Combine(root,"photos"); Directory.CreateDirectory(foreign); File.WriteAllText(Path.Combine(foreign,"a.jpg"),"x");
        bool no=false; try { Setup.CopyGame(quake,foreign,(s,d,t)=>{}); } catch(IOException) { no=true; } Check(no && Directory.GetFileSystemEntries(foreign).Length==1);
        bool other=false; try { Setup.RemoveGame(quake,true,d=>{}); } catch(IOException) { other=true; } Check(other && File.Exists(Path.Combine(quake,"id1/pak0.pak")));
        bool windows=false; try { Setup.CopyGame(quake,Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),"QWNext-test"),(s,d,t)=>{}); } catch(IOException) { windows=true; } Check(windows);
        Console.WriteLine("INSTALLER: PASS (install, install over, undo, leftovers, progress, busy game, keep and wipe, foreign folder, Program Files)");
    }
    static void Main() {
        string root=Path.Combine(Path.GetTempPath(),"qwnext-map-test-"+Guid.NewGuid().ToString("N"));
        try {
            string src=Path.Combine(root,"source"), dest=Path.Combine(root,"dest"), qw=Path.Combine(src,"qw");
            Directory.CreateDirectory(Path.Combine(qw,"maps"));
            using(var z=ZipFile.Open(Path.Combine(qw,"maps.pk3"),ZipArchiveMode.Create)) {
                using(var w=new StreamWriter(z.CreateEntry("maps/archived.bsp").Open())) w.Write("bsp");
                using(var w=new StreamWriter(z.CreateEntry("progs/player.mdl").Open())) w.Write("excluded");
                using(var w=new StreamWriter(z.CreateEntry("maps/loose.bsp").Open())) w.Write("old");
            }
            File.WriteAllText(Path.Combine(qw,"maps/loose.bsp"),"new");
            using(var w=new BinaryWriter(File.Create(Path.Combine(qw,"pak2.pak")))) {
                w.Write(new byte[]{80,65,67,75});w.Write(15);w.Write(64);w.Write(new byte[]{1,2,3});
                byte[] name=new byte[56];System.Text.Encoding.ASCII.GetBytes("maps/pak.bsp").CopyTo(name,0);w.Write(name);w.Write(12);w.Write(3);
            }
            Check(Setup.ImportMaps(src,dest)==4);
            Check(File.ReadAllText(Path.Combine(dest,"qw/maps/loose.bsp"))=="new");
            Check(File.Exists(Path.Combine(dest,"qw/maps/archived.bsp")) && File.Exists(Path.Combine(dest,"qw/maps/pak.bsp")));
            Check(!Directory.Exists(Path.Combine(dest,"qw/progs")));
            using(var z=ZipFile.Open(Path.Combine(qw,"evil.pk3"),ZipArchiveMode.Create)) z.CreateEntry("maps/../../outside.bsp");
            bool refused=false;try{Setup.ImportMaps(src,dest);}catch(InvalidDataException){refused=true;}Check(refused);
            WholeGame(root);
            Console.WriteLine("INSTALLER MAP IMPORT: PASS (loose, PAK, PK3, precedence, traversal)");
        } finally { if(Directory.Exists(root)) Directory.Delete(root,true); }
    }
}
