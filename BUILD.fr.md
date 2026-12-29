# Lumo 1.2

Le moteur Rust commun se trouve dans `src/engine.rs`. Windows utilise Tao, Wry, WebView2 et arboard. Android charge le même moteur en bibliothèque native par JNI avec une activité Java et les API Android de partage et de stockage. L’interface locale est intégrée dans `ui/index.html`. Voir aussi [le guide](Guide-Lumo.txt).

## Construire sous Windows

Installer Rust stable MSVC, les outils de compilation Visual Studio C++ et le SDK Windows.

```powershell
cargo test --locked --release --tests
cargo build --locked --release --bin lumo-desktop
```

Le binaire est dans `target/release/lumo-desktop.exe` avec le répertoire cible Cargo par défaut. Renommer ce fichier en `Lumo.exe` pour le distribuer.

Le test facultatif `isolated_clipboard` est exclu par défaut car il requiert la création d’une station Windows privée. Sur la machine de compilation, cette création a été refusée avant tout accès au presse-papiers. Le presse-papiers natif Windows reste à vérifier en usage réel.

## Construire Android

Prérequis sur Windows — Python 3.10 ou plus récent, JDK 17 sur le PATH, SDK Android plateforme 36, Build Tools 36.0.0 et NDK 28.2.13676358. Définir ANDROID_HOME si le SDK se trouve ailleurs que dans le dossier Android/Sdk de LocalAppData.

```powershell
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
python build-android.py
```

Le script produit `build/Lumo.apk` et vérifie sa signature. Il génère une clé de signature au premier lancement. Conserver `signature.p12` et `signature.pass` ensemble dans un emplacement privé et sauvegardé pour les mises à jour. La clé utilisée pour l’APK livré est exclue de l’archive. Une compilation avec une autre clé ne pourra pas être installée directement par-dessus cet APK.

## Fonctionnement et vérification

- UDP 43872 pour la découverte IPv4 et TCP 43872 pour une session chiffrée avec snow. Le mode QR utilise Noise NNpsk0 avec une clé aléatoire de 32 octets, valable deux minutes et utilisable une fois. Le mode manuel utilise Noise XX avec vérification visuelle des 12 caractères hexadécimaux. Les deux modes utilisent 25519, ChaChaPoly et BLAKE2s.
- Le QR est généré côté Windows avec qrcode et décodé sur Android avec rqrr. Les images restent locales. Le clavier Android facultatif permet au processus Lumo de recevoir les événements du presse-papiers en arrière-plan. Le clavier lui-même ne lit pas le champ actif. Lumo emploie un service au premier plan de type connectedDevice pendant la connexion.
- Les copies automatiques utilisent des trames de contrôle séparées et ne passent pas par l’historique WebView. Les messages de mise en pause sont transmis aux deux pairs. La limite automatique est de 256 Kio.
- Trames de 60 000 octets maximum pour les données. Les fichiers reçus sont préparés dans un fichier temporaire et confirmés après publication. Aucun fichier reçu n’est exécuté automatiquement.
- Le test Rust couvre les codes identiques, le refus, la reconnexion, le texte Unicode, les envois simultanés, les doublons, les chemins, les fichiers vides et l’interruption d’un transfert.
- Tests complémentaires effectués avec l’APK x86_64 dans un émulateur Android et un programme de test local utilisant le moteur Windows. Le QR a été importé par image. Le presse-papiers a été vérifié depuis une autre application avec et sans le clavier Lumo. Les essais sur téléphone physique, par caméra réelle et sur un Wi-Fi physique restent à faire. Aucun audit de sécurité indépendant n’a été réalisé.

