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
            bool again=false; try { Setup.CopyGame(quake,to,(s,d,t)=>{}); } catch(IOException) { again=true; } Check(again);
            string mine=Path.Combine(to,"qwnext/mine.cfg"); File.WriteAllText(mine,"mine");
            using(File.OpenRead(Path.Combine(to,"qwnext.exe"))) { bool open=false; try { Setup.RemoveGame(to,all==1,d=>{}); } catch(IOException) { open=true; } Check(open && File.Exists(mine)); }
            Setup.RemoveGame(to,all==1,d=>{});
            if (all==1) Check(!Directory.Exists(to));
            else { Check(File.ReadAllText(mine)=="mine" && Directory.GetFileSystemEntries(to,"*",SearchOption.AllDirectories).Length==2); Directory.Delete(to,true); }
        }
        bool other=false; try { Setup.RemoveGame(quake,true,d=>{}); } catch(IOException) { other=true; } Check(other && File.Exists(Path.Combine(quake,"id1/pak0.pak")));
        bool windows=false; try { Setup.CopyGame(quake,Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),"QWNext-test"),(s,d,t)=>{}); } catch(IOException) { windows=true; } Check(windows);
        Console.WriteLine("INSTALLER: PASS (install, progress, busy game, keep and wipe, foreign folder, Program Files)");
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
