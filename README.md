<div align="center">

<img src="android/res/drawable/lumo.png" width="76" alt="Lumo">

# Lumo

**Move files, photos and text between Windows and Android over your own Wi-Fi.**

[Download for Windows](https://github.com/Yomix90/Lumo/releases/latest/download/Lumo-1.2.exe) · [Download for Android](https://github.com/Yomix90/Lumo/releases/latest/download/Lumo-1.2.apk) · [Guide en français](Guide-Lumo.txt)

[![Lumo demo showing pairing, file transfer and clipboard sharing](media/demo.gif)](https://github.com/Yomix90/Lumo/releases/download/v1.2.0/Lumo-demo.mp4)

[Watch the 28-second video with sound](https://github.com/Yomix90/Lumo/releases/download/v1.2.0/Lumo-demo.mp4) · [Release notes and checksums](https://github.com/Yomix90/Lumo/releases/latest)

</div>

## Try it in a minute

1. Run the portable EXE on **Windows 10 or 11 x64** and install the APK on **Android 10 or later**. Use version 1.2 on both devices. The interface is in French.
2. Join the same trusted Wi-Fi network. On Windows, click **Afficher mon QR code**. On Android, tap **Scanner le QR code**. The code expires in two minutes. Keep it private.
3. Drag a PDF onto the Windows app and click **Envoyer**. Look in **Downloads → Lumo** on the phone. To send a photo back, use Android’s share menu and choose Lumo.

No account or cloud storage is required. One Windows PC pairs with one phone at a time. The video illustrates the interface with sample transfers. Its QR codes point to this repository.

## What happens when you copy text?

| Direction | With your usual Android keyboard |
| --- | --- |
| Windows → Android | Copy text on the PC, then paste it on the phone. |
| Android → Windows | Copy text, tap **Copier vers le PC** in the Lumo notification, then press **Ctrl + V**. Returning to Lumo also syncs the latest copy. |

[Android limits background clipboard reads](https://developer.android.com/about/versions/10/privacy/changes#clipboard-data). Allow notifications for the one-tap shortcut. Pause **Presse-papiers partagé** before copying passwords, access codes or confidential text. Automatic copies can replace the other device’s clipboard. They stay out of Lumo’s transfer history.

## How it works

- A shared [Rust engine](src/engine.rs) streams files in chunks. A separate queue handles clipboard changes during file transfers. Each file can be up to 4 GiB. Automatic clipboard text is limited to 256 KiB.
- Pairing uses [Noise](https://noiseprotocol.org/) via the Rust crate `snow`. The QR contains a single-use secret. Manual pairing requires matching the displayed code on both devices.
- Lumo tries to reconnect after a temporary network interruption while both apps stay running and the PC keeps its address. The reconnect key lives in memory. Restarting either app requires pairing again. Retry interrupted file transfers manually.
- Windows uses WebView2. Android uses a native Java shell with JNI. Both load the same bundled [interface](ui/index.html).

## Troubleshooting

**PC missing?** Use the PC’s displayed IPv4 address. Guest Wi-Fi or a VPN may isolate devices. Discovery uses UDP 43872 and transfers use TCP 43872. Restrict firewall access to trusted private networks.

**Installing a build?** The Windows executable is unsigned. The Android APK is signed locally and distributed outside Google Play. Compare downloads with the SHA-256 hashes on the release page. The protocol has not had an independent security audit.

## Build and contribute

See [build instructions in French](BUILD.fr.md). With Rust stable for Windows MSVC and the Visual Studio C++ build tools installed, run

```powershell
cargo test --release --locked --tests
cargo build --release --locked --bin lumo-desktop
```

The Windows clipboard isolation test requires a separate window station and is skipped by default.

If Lumo saves you time, **star the repository**. To [report an issue](https://github.com/Yomix90/Lumo/issues/new), include your Windows and Android versions, the transfer direction and what happened. Please omit pairing codes, private files and clipboard contents.
