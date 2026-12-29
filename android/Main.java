package app.lumo;
import android.app.*;
import android.content.*;
import android.database.Cursor;
import android.net.Uri;
import android.os.*;
import android.provider.*;
import android.view.*;
import android.webkit.*;
import android.widget.*;
import java.io.*;
import java.util.*;
import java.util.concurrent.*;
import org.json.JSONObject;

public class Main extends Activity {
    static {System.loadLibrary("lumo");}
    private static native void init(String dir);
    private static native String next();
    static native void action(String op,String data,String name);
    static native String decode(byte[] image,int w,int h);
    private boolean linked,syncing;
    static boolean activeSync;
    static long lastQuick;
    private long seen;
    private final String clipLabel="Lumo-"+UUID.randomUUID();
    private ClipboardManager clips;
    private final ClipboardManager.OnPrimaryClipChangedListener listener=this::checkClip;
    private boolean keyboardActive(){
        String name=Settings.Secure.getString(getContentResolver(),Settings.Secure.DEFAULT_INPUT_METHOD);
        ComponentName component=name==null?null:ComponentName.unflattenFromString(name);
        return component!=null&&component.getPackageName().equals(getPackageName());
    }
    private void keyboardState(){
        boolean enabled=false;
        for(android.view.inputmethod.InputMethodInfo info:getSystemService(android.view.inputmethod.InputMethodManager.class).getEnabledInputMethodList()){
            if(info.getPackageName().equals(getPackageName()))enabled=true;
        }
        emit("keyboard","state",keyboardActive()?"active":enabled?"enabled":"off");
    }
    private void checkClip(){
        if(!syncing||!linked||(!hasWindowFocus()&&!keyboardActive())||getSystemService(KeyguardManager.class).isDeviceLocked())return;
        try{
            ClipDescription desc=clips.getPrimaryClipDescription();
            if(desc==null||desc.getTimestamp()<=Math.max(seen,lastQuick))return;
            if(!desc.hasMimeType("text/*")||clipLabel.contentEquals(desc.getLabel()==null?"":desc.getLabel()))return;
            PersistableBundle extras=desc.getExtras();
            if(extras!=null&&extras.getBoolean("android.content.extra.IS_SENSITIVE",false))return;
            ClipData clip=clips.getPrimaryClip();
            if(clip==null||clip.getItemCount()==0||clip.getDescription().getTimestamp()!=desc.getTimestamp())return;
            seen=desc.getTimestamp();
            ClipData.Item item=clip.getItemAt(0);
            if(item.getUri()!=null||item.getIntent()!=null||item.getText()==null||item.getText().length()==0)return;
            action("clip",item.getText().toString(),"");
            event("{\"e\":\"pulse\",\"out\":true}");
        }catch(Exception e){error("Lecture du presse-papiers indisponible.");}
    }
    @Override public void onWindowFocusChanged(boolean focus){
        super.onWindowFocusChanged(focus);
        if(focus&&ready){keyboardState();checkClip();}
    }
    private void sync(boolean enable){
        if(syncing==enable)return;
        syncing=enable;activeSync=enable;
        if(enable){
            seen=System.currentTimeMillis();
            clips.addPrimaryClipChangedListener(listener);
        }else clips.removePrimaryClipChangedListener(listener);
    }
    private void receive(String json){
        try{
            JSONObject o=new JSONObject(json);
            switch(o.optString("e")){
                case "online":
                    linked=true;keyboardState();
                    try{startForegroundService(new Intent(this,LinkService.class));}
                    catch(Exception e){error("Gardez Lumo ouvert pour maintenir la connexion.");}
                    if(Build.VERSION.SDK_INT>=33&&checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)!=0
                       &&!getPreferences(0).getBoolean("asked",false)){
                        getPreferences(0).edit().putBoolean("asked",true).apply();
                        requestPermissions(new String[]{android.Manifest.permission.POST_NOTIFICATIONS},30);
                    }
                    break;
                case "reconnecting":linked=false;sync(false);break;
                case "offline":linked=false;sync(false);stopService(new Intent(this,LinkService.class));break;
                case "sync":sync(linked&&o.optBoolean("enabled")&&o.optBoolean("remote"));break;
                case "clip":
                    if(syncing&&linked){
                        ClipData clip=ClipData.newPlainText(clipLabel,o.getString("body"));
                        PersistableBundle extras=new PersistableBundle();
                        extras.putBoolean("android.content.extra.IS_SENSITIVE",true);
                        clip.getDescription().setExtras(extras);
                        clips.setPrimaryClip(clip);
                        event("{\"e\":\"pulse\",\"out\":false}");
                    }
                    return;
            }
            event(json);
        }catch(Exception e){error("Impossible de mettre à jour le presse-papiers.");}
    }
    private static Context app;
    private WebView browser;
    private boolean ready;
    private final Handler main=new Handler(Looper.getMainLooper());
    private final ExecutorService files=Executors.newSingleThreadExecutor();
    private final Map<String,Uri> items=new HashMap<>();
    private final Runnable pump=new Runnable(){
        public void run(){
            if(ready){
                for(int i=0;i<24;i++){
                    String s=next(); if(s==null)break;
                    receive(s);
                }
                main.postDelayed(this,110);
            }
        }
    };
    @Override public void onCreate(Bundle state){
        super.onCreate(state);
        app=getApplicationContext();
        clips=getSystemService(ClipboardManager.class);
        init(getCacheDir().getAbsolutePath());
        getWindow().setStatusBarColor(0xfff6f7fb);
        getWindow().setNavigationBarColor(0xfff6f7fb);
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR|View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        FrameLayout frame=new FrameLayout(this);
        browser=new WebView(this);
        frame.addView(browser);
        if(Build.VERSION.SDK_INT>=35){
            frame.setOnApplyWindowInsetsListener((v,w)->{
                android.graphics.Insets in=w.getInsets(WindowInsets.Type.systemBars()|WindowInsets.Type.displayCutout()|WindowInsets.Type.ime());
                v.setPadding(in.left,in.top,in.right,in.bottom);
                return WindowInsets.CONSUMED;
            });
        }
        setContentView(frame);
        WebSettings settings=browser.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setBlockNetworkLoads(true);
        browser.setWebViewClient(new WebViewClient(){
            public boolean shouldOverrideUrlLoading(WebView view,WebResourceRequest request){return true;}
        });
        browser.addJavascriptInterface(new Bridge(),"Lumo");
        browser.loadUrl("file:///android_asset/index.html");
    }
    private void event(String json){if(ready)browser.evaluateJavascript("window.dispatchLumo("+json+")",null);}
    private void emit(String type,String... pairs){
        try{
            JSONObject o=new JSONObject().put("e",type);
            for(int i=0;i<pairs.length;i+=2)o.put(pairs[i],pairs[i+1]);
            main.post(()->event(o.toString()));
        }catch(Exception ignored){}
    }
    private void error(String message){emit("error","msg",message);}
    private class Bridge {
        @JavascriptInterface public void post(String json){
            try{
                JSONObject o=new JSONObject(json);
                String op=o.getString("op"), data=o.optString("data","");
                main.post(()->handle(op,data));
            }catch(Exception ignored){}
        }
    }
    private void handle(String op,String data){
        if(isDestroyed())return;
        try{
            ClipboardManager cb=getSystemService(ClipboardManager.class);
            switch(op){
                case "ready":
                    if(!ready){ready=true;main.post(pump);share(getIntent());action("scan","","");keyboardState();
                        action("sync",getPreferences(0).getBoolean("sync",true)?"1":"0","");}
                    break;
                case "qr":startActivityForResult(new Intent(this,Scan.class),19);break;
                case "settings":startActivity(new Intent(Settings.ACTION_INPUT_METHOD_SETTINGS));break;
                case "keyboard":getSystemService(android.view.inputmethod.InputMethodManager.class).showInputMethodPicker();break;
                case "sync":if(!"1".equals(data))sync(false);
                    getPreferences(0).edit().putBoolean("sync","1".equals(data)).apply();
                    action(op,data,"");break;
                case "approve":case "connect":case "disconnect":case "scan":case "text":
                    action(op,data,"");break;
                case "pick":case "photos":
                    Intent pick=new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                        .setType(op.equals("photos")?"image/*":"*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE,true);
                    startActivityForResult(pick,7);break;
                case "folder":startActivity(new Intent(DownloadManager.ACTION_VIEW_DOWNLOADS));break;
                case "copy":cb.setPrimaryClip(ClipData.newPlainText("Lumo",data));emit("copied");break;
                case "paste":
                    ClipData clip=cb.getPrimaryClip();
                    if(clip==null||clip.getItemCount()<1){error("Presse-papiers vide.");break;}
                    ClipData.Item item=clip.getItemAt(0);
                    if(item.getUri()!=null)stage(item.getUri());
                    else if(item.getText()!=null)emit("paste","body",item.getText().toString());
                    else error("Aucun texte ni image à coller.");
                    break;
                case "remove":items.remove(data);break;
                case "file":
                    Uri uri=items.remove(data);
                    if(uri!=null)files.execute(()->prepare(uri));break;
            }
        }catch(Exception e){error("Action indisponible. Les fichiers reçus sont dans Téléchargements / Lumo.");}
    }
    private void share(Intent i){
        if(i==null)return;
        if(Intent.ACTION_SEND.equals(i.getAction())){
            Uri u=i.getParcelableExtra(Intent.EXTRA_STREAM);
            CharSequence t=i.getCharSequenceExtra(Intent.EXTRA_TEXT);
            if(u!=null)stage(u);else if(t!=null)emit("paste","body",t.toString());
        }else if(Intent.ACTION_SEND_MULTIPLE.equals(i.getAction())){
            ArrayList<Uri> uris=i.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if(uris!=null)for(Uri u:uris)stage(u);
        }
        setIntent(new Intent());
    }
    @Override protected void onNewIntent(Intent i){super.onNewIntent(i);if(ready)share(i);else setIntent(i);}
    @Override protected void onActivityResult(int request,int result,Intent data){
        super.onActivityResult(request,result,data);
        if(request==19&&result==RESULT_OK&&data!=null){
            String code=data.getStringExtra("qr");
            if(code!=null&&!linked){emit("linking");action("qr",code,"");}
        }
        if(request==7&&result==RESULT_OK&&data!=null){
            ClipData clip=data.getClipData();
            if(clip!=null){for(int i=0;i<clip.getItemCount();i++)stage(clip.getItemAt(i).getUri());}
            else stage(data.getData());
        }
    }
    private String[] meta(Uri uri){
        String[] row={"Fichier","0"};
        try(Cursor c=getContentResolver().query(uri,new String[]{OpenableColumns.DISPLAY_NAME,OpenableColumns.SIZE},null,null,null)){
            if(c!=null&&c.moveToFirst()){
                if(!c.isNull(0))row[0]=c.getString(0);
                if(!c.isNull(1))row[1]=c.getString(1);
            }
        }catch(Exception ignored){}
        return row;
    }
    private void stage(Uri uri){
        if(uri==null||!"content".equals(uri.getScheme())){error("Choisissez un fichier depuis votre téléphone.");return;}
        String key=UUID.randomUUID().toString();items.put(key,uri);
        files.execute(()->{
            String[] m=meta(uri);
            emit("stage","key",key,"name",m[0],"size",m[1]);
        });
    }
    private void prepare(Uri uri){
        File tmp=null;
        try{
            String name=meta(uri)[0];
            tmp=File.createTempFile("out-",".part",getCacheDir());
            try(InputStream in=getContentResolver().openInputStream(uri);OutputStream out=new FileOutputStream(tmp)){
                byte[] buffer=new byte[131072];int n;long total=0;
                while((n=in.read(buffer))!=-1){
                    total+=n;if(total>4294967296L)throw new IOException();
                    out.write(buffer,0,n);
                }
            }
            action("file",tmp.getAbsolutePath(),name);
        }catch(Exception e){if(tmp!=null)tmp.delete();error("Vérifiez l’accès au fichier, sa taille et l’espace disponible.");}
    }
    public static String publish(String path,String name){
        ContentResolver r=app.getContentResolver();
        Uri uri=null;
        try{
            ContentValues vals=new ContentValues();
            vals.put(MediaStore.Downloads.DISPLAY_NAME,name);
            vals.put(MediaStore.Downloads.RELATIVE_PATH,Environment.DIRECTORY_DOWNLOADS+"/Lumo/");
            String ext=name.substring(name.lastIndexOf('.')+1).toLowerCase(Locale.ROOT);
            String type=MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
            vals.put(MediaStore.Downloads.MIME_TYPE,type==null?"application/octet-stream":type);
            vals.put(MediaStore.Downloads.IS_PENDING,1);
            uri=r.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI,vals);
            if(uri==null)return null;
            try(InputStream in=new FileInputStream(path);OutputStream out=r.openOutputStream(uri)){
                byte[] buf=new byte[131072];int n;
                while((n=in.read(buf))!=-1)out.write(buf,0,n);
            }
            vals.clear();vals.put(MediaStore.Downloads.IS_PENDING,0);
            if(r.update(uri,vals,null,null)<1)throw new IOException();
            try(Cursor c=r.query(uri,new String[]{OpenableColumns.DISPLAY_NAME},null,null,null)){
                if(c!=null&&c.moveToFirst())return c.getString(0);
            }
            return name;
        }catch(Exception e){if(uri!=null)try{r.delete(uri,null,null);}catch(Exception ignored){}return null;}
    }
    @Override protected void onDestroy(){
        sync(false);stopService(new Intent(this,LinkService.class));
        ready=false;main.removeCallbacks(pump);action("disconnect","","");
        files.shutdownNow();browser.destroy();super.onDestroy();
    }
}
