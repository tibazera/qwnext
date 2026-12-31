using System;
using System.IO;
using System.IO.Compression;
class TestInstallerMaps {
    static void Check(bool ok) { if (!ok) throw new Exception("map import check failed"); }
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
            Console.WriteLine("INSTALLER MAP IMPORT: PASS (loose, PAK, PK3, precedence, traversal)");
        } finally { if(Directory.Exists(root)) Directory.Delete(root,true); }
    }
}
