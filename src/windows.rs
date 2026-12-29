use arboard::SetExtWindows;
use lumo::{addresses, store_file, Engine, Source};
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::PathBuf, process::Command, thread};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::IconExtWindows,
    window::{Icon, WindowBuilder},
};
use wry::{DragDropEvent, WebContext, WebViewBuilder};
#[link(name = "user32")]
extern "system" {
    fn GetClipboardSequenceNumber() -> u32;
    fn IsClipboardFormatAvailable(format: u32) -> i32;
    fn RegisterClipboardFormatA(name: *const u8) -> u32;
}
fn serial() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
fn monitorable() -> bool {
    unsafe {
        IsClipboardFormatAvailable(13) != 0
            && IsClipboardFormatAvailable(15) == 0
            && [
                c"ExcludeClipboardContentFromMonitorProcessing",
                c"CanIncludeInClipboardHistory",
                c"CanUploadToCloudClipboard",
            ]
            .iter()
            .all(|s| IsClipboardFormatAvailable(RegisterClipboardFormatA(s.as_ptr().cast())) == 0)
    }
}
enum Msg {
    Tick,
    Native(Value),
    Ui(Value),
    Stage(Vec<PathBuf>, bool),
}
fn clipboard() -> anyhow::Result<Msg> {
    let mut cb = arboard::Clipboard::new()?;
    if let Ok(files) = cb.get().file_list() {
        if !files.is_empty() {
            return Ok(Msg::Stage(files, false));
        }
    }
    if let Ok(img) = cb.get_image() {
        let p = std::env::temp_dir().join(format!("Capture-{:08x}.png", getrandom::u32().unwrap()));
        let out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)?;
        let mut enc = png::Encoder::new(out, img.width as u32, img.height as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?.write_image_data(&img.bytes)?;
        return Ok(Msg::Stage(vec![p], true));
    }
    Ok(Msg::Native(json!({"e":"paste","body":cb.get_text()?})))
}
pub fn run() -> anyhow::Result<()> {
    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Lumo")
        .with_inner_size(LogicalSize::new(1000., 760.))
        .with_min_inner_size(LogicalSize::new(680., 570.))
        .with_window_icon(Icon::from_resource(1, None).ok())
        .build(&event_loop)?;
    let proxy = event_loop.create_proxy();
    let root = dirs::download_dir()
        .or_else(dirs::document_dir)
        .unwrap_or(std::env::current_dir()?)
        .join("Lumo");
    let app = Engine::new(
        root.clone(),
        Box::new(move |v| {
            let _ = proxy.send_event(Msg::Native(v));
        }),
        Box::new(store_file),
    );
    let proxy = event_loop.create_proxy();
    let drop_proxy = proxy.clone();
    let mut context =
        WebContext::new(dirs::data_local_dir().map(|d| d.join("Lumo").join("WebView")));
    let first_page = std::sync::atomic::AtomicBool::new(true);
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(include_str!("../ui/index.html"))
        .with_background_color((246, 247, 250, 255))
        .with_navigation_handler(move |_| {
            first_page.swap(false, std::sync::atomic::Ordering::Relaxed)
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_drag_drop_handler(move |ev| {
            let msg = match ev {
                DragDropEvent::Drop { paths, .. } => Msg::Stage(paths, false),
                DragDropEvent::Enter { .. } => Msg::Native(json!({"e":"drag","on":true})),
                DragDropEvent::Leave => Msg::Native(json!({"e":"drag","on":false})),
                _ => return true,
            };
            let _ = drop_proxy.send_event(msg);
            true
        })
        .with_ipc_handler(move |req| {
            if let Ok(v) = serde_json::from_str(req.body()) {
                let _ = proxy.send_event(Msg::Ui(v));
            }
        })
        .build(&window)?;
    let mut staged = HashMap::new();
    let pause_file = dirs::data_local_dir().map(|d| d.join("Lumo").join("paused"));
    let mut serving = false;
    let mut seen = 0;
    let mut syncing = false;
    let timer = event_loop.create_proxy();
    let monitor = app.clone();
    thread::spawn(move || loop {
        thread::sleep(std::time::Duration::from_millis(130));
        if monitor.sync_enabled() && timer.send_event(Msg::Tick).is_err() {
            break;
        }
    });
    let proxy = event_loop.create_proxy();
    event_loop.run(move|event,_,flow|{
 *flow=ControlFlow::Wait;
 let js=|v:Value|{let _=view.evaluate_script(&format!("window.dispatchLumo({})",v));};
 match event{
 Event::WindowEvent{event:WindowEvent::CloseRequested,..}=>{app.disconnect();staged.clear();*flow=ControlFlow::Exit;},
 Event::UserEvent(Msg::Tick) if syncing && app.sync_enabled()=>{
    let now=serial();
    if now!=0 && seen!=now{
        if !monitorable(){seen=now}
        else if let Ok(text)=arboard::Clipboard::new().and_then(|mut c|c.get_text()){
            if now==serial() && monitorable(){
                seen=now;
                if !text.is_empty(){
                    app.clip(text);
                    js(json!({"e":"pulse","out":true}));
                }
            }
        }
    }
 }
 Event::UserEvent(Msg::Native(v))=>{
    match v["e"].as_str().unwrap_or(""){
        "clip"=>{
            if syncing && app.sync_enabled(){
                if let Some(body)=v["body"].as_str(){
                    if arboard::Clipboard::new().and_then(|mut c|c.set().exclude_from_monitoring().text(body.to_owned())).is_ok(){
                        seen=serial(); js(json!({"e":"pulse","out":false}));
                    }else{app.error("Presse-papiers Windows indisponible.")}
                }
            }
        }
        "sync"|"offline"=>{
            let next=v["e"]=="sync" && app.sync_enabled();
            if !syncing && next{seen=serial()}
            syncing=next;js(v)
        }
        _=>js(v)
    }
 }
 Event::UserEvent(Msg::Stage(paths,temp))=>{
 js(json!({"e":"drag","on":false}));
 for p in paths{
 if !p.is_file(){app.error("Sélectionnez des fichiers individuels.");continue}
 let name=p.file_name().unwrap_or_default().to_string_lossy().to_string();
 let key=format!("{:016x}",getrandom::u64().unwrap());
 let size=p.metadata().map(|m|m.len()).unwrap_or_default();
 let source=if temp{Source::Temp(p)}else{Source::File(p)};
 staged.insert(key.clone(),(source,name.clone()));
 js(json!({"e":"stage","key":key,"name":name,"size":size}));
 }
 }
 Event::UserEvent(Msg::Ui(v))=>{
 let data=v["data"].as_str().unwrap_or("");
 match v["op"].as_str().unwrap_or(""){
 "qr"=>{
    if !serving{app.error("Vérifiez le réseau et fermez les autres instances de Lumo.")}
    else{match app.ticket(&addresses()).and_then(|s|lumo::qr_matrix(&s)){
        Ok(rows)=>js(json!({"e":"qr","rows":rows})),
        Err(_)=>app.error("Aucune adresse disponible. Vérifiez le Wi-Fi.")
    }}
 }
 "cancelQr"=>app.cancel_ticket(),
 "sync"=>{
   app.set_sync(data=="1");
   if let Some(p)=pause_file.as_ref(){
     if data=="1"{let _=fs::remove_file(p);}
     else if fs::write(p,b"paused").is_err(){app.error("Pause active pour cette session uniquement.")}
   }
 }
 "ready"|"scan"=>{
 if v["op"]=="ready"{app.set_sync(!pause_file.as_ref().is_some_and(|p|p.exists()));}
 if !serving{serving=app.serve().is_ok();}
 js(json!({"e":"host","ips":addresses(),"serving":serving}));
 }
 "approve"=>app.approve(),"disconnect"=>app.disconnect(),
 "text"=>app.send(Source::Text(data.into()),"Texte"),
 "pick"|"photos"=>{
 let tx=proxy.clone();let photo=v["op"]=="photos";
 thread::spawn(move||{
 let mut d=rfd::FileDialog::new().set_title("Sélectionner les fichiers");
 if photo{d=d.add_filter("Images",&["png","jpg","jpeg","heic","webp","gif","avif","bmp"]);}
 if let Some(files)=d.pick_files(){let _=tx.send_event(Msg::Stage(files,false));}
 });
 }
 "remove"=>{staged.remove(data);}
 "file"=>{if let Some((src,n))=staged.remove(data){app.send(src,&n);}}
 "folder"=>{if fs::create_dir_all(&root).is_err()||Command::new("explorer.exe").arg(&root).spawn().is_err(){app.error("Impossible d’ouvrir Téléchargements / Lumo.")}}
 "copy"=>{if arboard::Clipboard::new().and_then(|mut c|c.set_text(data.to_owned())).is_ok(){js(json!({"e":"copied"}))}else{app.error("Presse-papiers indisponible.")}}
 "paste"=>{let tx=proxy.clone();thread::spawn(move||{let _=tx.send_event(clipboard().unwrap_or_else(|_|Msg::Native(json!({"e":"error","msg":"Aucun texte, fichier ou image à coller."}))));});}
 _=>()
 }
 }
 _=>()
 }
 })
}
