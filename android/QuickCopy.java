package app.lumo;
import android.app.*;
import android.os.*;
import android.content.*;
import android.widget.*;
public class QuickCopy extends Activity{
 boolean done;
 protected void onCreate(Bundle state){super.onCreate(state);TextView v=new TextView(this);v.setText("Copie vers le PC…");v.setPadding(50,40,50,40);setContentView(v);}
 public void onWindowFocusChanged(boolean focus){
 super.onWindowFocusChanged(focus);if(!focus||done)return;done=true;
 String msg="Connexion ou partage indisponible.";
 try{
 if(Main.activeSync&&!getSystemService(KeyguardManager.class).isDeviceLocked()){
 ClipData c=getSystemService(ClipboardManager.class).getPrimaryClip();
 msg="Aucun texte disponible.";
 if(c!=null&&c.getItemCount()>0&&c.getItemAt(0).getText()!=null){
 PersistableBundle b=c.getDescription().getExtras();
 String text=c.getItemAt(0).getText().toString();
 if(b!=null&&b.getBoolean("android.content.extra.IS_SENSITIVE",false))msg="Copie protégée ou déjà reçue.";
 else if(text.isEmpty()||text.getBytes("UTF-8").length>262144)msg="Texte vide ou trop long.";
 else{Main.lastQuick=c.getDescription().getTimestamp();Main.action("clip",text,"");msg="Copie envoyée vers le PC";}
 }
 }
 }catch(Exception e){msg="Presse-papiers indisponible.";}
 Toast.makeText(this,msg,Toast.LENGTH_SHORT).show();finish();
 }
}
