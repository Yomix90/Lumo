use lumo::*;
use serde_json::Value;
use std::{
    fs,
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{
        mpsc::{channel, Receiver},
        Arc,
    },
    time::Duration,
};
fn node(root: &Path) -> (Arc<Engine>, Receiver<Value>) {
    let (tx, rx) = channel();
    (
        Engine::new(
            root.into(),
            Box::new(move |v| {
                let _ = tx.send(v);
            }),
            Box::new(store_file),
        ),
        rx,
    )
}
#[test]
fn qr_and_clipboard() {
    let (pc, a) = node(Path::new("."));
    let (phone, b) = node(Path::new("."));
    let qr = pc
        .ticket(&["192.168.1.125".to_owned(), "10.0.0.1".to_owned()])
        .unwrap();
    let rows = qr_matrix(&qr).unwrap();
    let n = (rows.len() + 8) * 6;
    let mut y = vec![255; n * n];
    for i in 24..n - 24 {
        for j in 24..n - 24 {
            if rows[i / 6 - 4].as_bytes()[j / 6 - 4] == b'1' {
                y[i * n + j] = 0
            }
        }
    }
    let decoded = read_qr(&y, n, n).unwrap();
    assert_eq!(qr, decoded);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let connect = || {
        let s = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        phone.attach_qr(s, &decoded).unwrap();
        pc.attach(listener.accept().unwrap().0, false)
    };
    connect();
    expect(&a, "online");
    expect(&b, "online");
    expect(&a, "sync");
    expect(&b, "sync");
    let t = "Copié 🙂 è 中文".repeat(10000);
    pc.clip(t.clone());
    assert_eq!(expect(&b, "clip")["body"], t);
    phone.clip("Retour".to_string());
    assert_eq!(expect(&a, "clip")["body"], "Retour");
    assert!(b.recv_timeout(Duration::from_millis(200)).is_err());
    phone.set_sync(false);
    expect(&a, "sync");
    expect(&b, "sync");
    pc.clip("bloqué".into());
    phone.clip("bloqué".into());
    assert!(a.recv_timeout(Duration::from_millis(150)).is_err());
    assert!(b.recv_timeout(Duration::from_millis(150)).is_err());
    phone.set_sync(true);
    expect(&a, "sync");
    expect(&b, "sync");
    phone.clip("OK".to_string());
    assert_eq!(expect(&a, "clip")["body"], "OK");
    phone.disconnect();
    expect(&a, "offline");
    expect(&b, "offline");
    connect();
    assert_eq!(
        a.recv_timeout(Duration::from_secs(5)).unwrap()["e"],
        "offline"
    );
    expect(&b, "offline");
}
fn expect(rx: &Receiver<Value>, event: &str) -> Value {
    loop {
        let v = rx.recv_timeout(Duration::from_secs(12)).unwrap();
        if v["e"] == event {
            return v;
        }
        assert_ne!(v["e"], "error", "{v}");
        assert_ne!(v["e"], "offline", "{v}");
    }
}
#[test]
fn encrypted_duplex() {
    let root = std::env::temp_dir().join(format!("lumo-test-{}", std::process::id()));
    let a_dir = root.join("pc");
    let b_dir = root.join("android");
    fs::create_dir_all(&a_dir).unwrap();
    fs::create_dir_all(&b_dir).unwrap();
    let (pc, a) = node(&a_dir);
    let (phone, b) = node(&b_dir);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let connect = || {
        let s = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        phone.attach(s, true);
        pc.attach(listener.accept().unwrap().0, false);
        assert_eq!(expect(&a, "pair")["code"], expect(&b, "pair")["code"]);
    };
    connect();
    pc.approve();
    assert!(a.recv_timeout(Duration::from_millis(300)).is_err());
    phone.disconnect();
    expect(&b, "offline");
    expect(&a, "offline");
    connect();
    pc.approve();
    phone.approve();
    expect(&a, "online");
    expect(&b, "online");
    let body = "Bonjour 📎\nÉté مرحبا".repeat(5000);
    pc.send(Source::Text(body.clone()), "Texte");
    assert_eq!(expect(&b, "done")["body"], body);
    expect(&a, "ack");
    let data: Vec<u8> = (0..=255).cycle().take(8_000_123).collect();
    let path = root.join("test");
    fs::write(&path, &data).unwrap();
    fs::write(b_dir.join("photo.jpg"), b"original").unwrap();
    pc.send(Source::File(path.clone()), "photo.jpg");
    phone.send(Source::File(path.clone()), "../doc.pdf");
    for r in [&a, &b] {
        let mut done = false;
        let mut ack = false;
        while !done || !ack {
            let v = r.recv_timeout(Duration::from_secs(25)).unwrap();
            match v["e"].as_str().unwrap() {
                "done" => done = true,
                "ack" => ack = true,
                "error" | "offline" => panic!("{v}"),
                _ => (),
            }
        }
    }
    assert_eq!(fs::read(b_dir.join("photo.jpg")).unwrap(), b"original");
    assert!(fs::read(b_dir.join("photo (1).jpg")).unwrap() == data);
    assert!(fs::read(a_dir.join("_doc.pdf")).unwrap() == data);
    fs::write(&path, b"").unwrap();
    phone.send(Source::File(path), "vide.txt");
    expect(&a, "done");
    expect(&b, "ack");
    assert_eq!(fs::metadata(a_dir.join("vide.txt")).unwrap().len(), 0);
    let large = root.join("large.bin");
    fs::File::create(&large)
        .unwrap()
        .set_len(64 * 1024 * 1024)
        .unwrap();
    pc.send(Source::File(large), "interrompu.bin");
    expect(&b, "progress");
    phone.disconnect();
    while a.recv_timeout(Duration::from_secs(10)).unwrap()["e"] != "offline" {}
    expect(&b, "offline");
    assert!(!b_dir.join("interrompu.bin").exists());
    assert!(fs::read_dir(&b_dir).unwrap().all(|p| !p
        .unwrap()
        .file_name()
        .to_string_lossy()
        .ends_with(".part")));
    fs::remove_dir_all(root).unwrap();
}
