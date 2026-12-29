"""Compilation de l'APK sur Windows, sans Gradle. Python 3.10+, JDK 17."""
from pathlib import Path
import os, subprocess as sp, zipfile, secrets, shutil, sys
base=Path(__file__).resolve().parent
os.chdir(base)
sdk=Path(os.environ.get("ANDROID_HOME",Path(os.environ["LOCALAPPDATA"])/"Android/Sdk"))
bt=sdk/"build-tools/36.0.0"
jar=sdk/"platforms/android-36/android.jar"
ndk=sdk/"ndk/28.2.13676358/toolchains/llvm/prebuilt/windows-x86_64/bin"
out=base/"build"
out.mkdir(exist_ok=True)
target=Path(os.environ.get("CARGO_TARGET_DIR","target")).resolve()
def run(*args):
    print(">",args[0],flush=True)
    sp.run(list(map(str,args)),check=True)
abis={"x86_64":"x86_64-linux-android","arm64-v8a":"aarch64-linux-android","armeabi-v7a":"armv7-linux-androideabi"}
extra=os.environ.pop("RUSTFLAGS","")
if "--x86" in sys.argv: abis={"x86_64":abis["x86_64"]}
for abi,t in abis.items():
    clang=t.replace("armv7-","armv7a-")+"29-clang.cmd"
    os.environ["CARGO_TARGET_"+t.upper().replace("-","_")+"_LINKER"]=str(ndk/clang)
    os.environ["CARGO_TARGET_"+t.upper().replace("-","_")+"_RUSTFLAGS"]=(extra+" -C link-arg=-Wl,-z,max-page-size=16384").strip()
    run("cargo","build","--locked","--release","--lib","--target",t)
if "--lib" in sys.argv: sys.exit()
classes=out/"classes"
if classes.exists(): shutil.rmtree(classes)
classes.mkdir()
run("javac","-encoding","UTF-8","-source","8","-target","8","-classpath",jar,"-d",classes,*Path("android").glob("*.java"))
run(bt/"d8.bat","--release","--min-api","29","--lib",jar,"--output",out,*classes.rglob("*.class"))
apk=out/"raw.apk"
run(bt/"aapt.exe","package","-f","-M","android/AndroidManifest.xml","-S","android/res","-A","ui","-I",jar,"-F",apk)
with zipfile.ZipFile(apk,"a",zipfile.ZIP_DEFLATED) as z:
    z.write(out/"classes.dex","classes.dex")
    for abi,t in abis.items(): z.write(target/t/"release/liblumo.so","lib/"+abi+"/liblumo.so")
run(bt/"zipalign.exe","-f","4",apk,out/"aligned.apk")
key=base/"signature.p12"
pwd=base/"signature.pass"
if not key.exists():
    pwd.write_text(secrets.token_hex(24),encoding="ascii")
    run("keytool","-genkeypair","-alias","lumo","-keystore",key,"-storepass:file",pwd,"-keyalg","RSA","-keysize","3072","-validity","10000","-dname","CN=Lumo")
run(bt/"apksigner.bat","sign","--ks",key,"--ks-pass","file:"+str(pwd),"--out",out/"Lumo.apk",out/"aligned.apk")
run(bt/"apksigner.bat","verify","--verbose",out/"Lumo.apk")

