use super::*;
use jni::{
    objects::{JClass, JString, JValue},
    sys::jstring,
    JNIEnv,
};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{
        mpsc::{channel, Receiver},
        Arc, Mutex, OnceLock,
    },
};
static APP: OnceLock<(Arc<Engine>, Mutex<Receiver<Value>>)> = OnceLock::new();
fn string(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(|v| v.into()).unwrap_or_default()
}
#[no_mangle]
pub extern "system" fn Java_app_lumo_Main_init(mut env: JNIEnv, class: JClass, dir: JString) {
    let root = PathBuf::from(string(&mut env, &dir));
    APP.get_or_init(|| {
        let vm = env.get_java_vm().unwrap();
        let class = env.new_global_ref(class).unwrap();
        let (tx, rx) = channel();
        let core = Engine::new(
            root,
            Box::new(move |v| {
                let _ = tx.send(v);
            }),
            Box::new(move |path, name| {
                let mut env = vm.attach_current_thread()?;
                let path = env.new_string(path.to_string_lossy())?;
                let name = env.new_string(name)?;
                let value = env
                    .call_static_method(
                        &class,
                        "publish",
                        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                        &[JValue::Object(&path), JValue::Object(&name)],
                    )?
                    .l()?;
                anyhow::ensure!(!value.is_null(), "Impossible d’enregistrer le fichier");
                Ok(string(&mut env, &value.into()))
            }),
        );
        (core, Mutex::new(rx))
    });
}
#[no_mangle]
pub extern "system" fn Java_app_lumo_Main_next(env: JNIEnv, _: JClass) -> jstring {
    let Some((_, rx)) = APP.get() else {
        return std::ptr::null_mut();
    };
    let Ok(v) = rx.lock().unwrap().try_recv() else {
        return std::ptr::null_mut();
    };
    env.new_string(v.to_string())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
pub extern "system" fn Java_app_lumo_Main_action(
    mut env: JNIEnv,
    _: JClass,
    op: JString,
    data: JString,
    name: JString,
) {
    let Some((app, _)) = APP.get() else { return };
    let data = string(&mut env, &data);
    match string(&mut env, &op).as_str() {
        "qr" => app.scan_result(&data),
        "clip" => app.clip(data),
        "sync" => app.set_sync(data == "1"),
        "connect" => app.connect(&data),
        "scan" => app.discover(),
        "approve" => app.approve(),
        "disconnect" => app.disconnect(),
        "text" => app.send(Source::Text(data), "Texte"),
        "file" => app.send(Source::Temp(data.into()), &string(&mut env, &name)),
        _ => (),
    }
}
#[no_mangle]
pub extern "system" fn Java_app_lumo_Main_decode(
    env: JNIEnv,
    _: JClass,
    bytes: jni::objects::JByteArray,
    w: i32,
    h: i32,
) -> jstring {
    env.convert_byte_array(bytes)
        .ok()
        .and_then(|b| read_qr(&b, w as usize, h as usize))
        .and_then(|s| env.new_string(s).ok())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
