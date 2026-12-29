package app.lumo;
import android.app.*;
import android.content.*;
import android.os.IBinder;
public final class LinkService extends Service {
    public IBinder onBind(Intent in){return null;}
    public int onStartCommand(Intent i,int flags,int id){
        if(i!=null && "stop".equals(i.getAction())){
            Main.action("disconnect","","");stopSelf();return START_NOT_STICKY;
        }
        String channel="device";
        NotificationManager m=getSystemService(NotificationManager.class);
        m.createNotificationChannel(new NotificationChannel(channel,"Connexion au PC",NotificationManager.IMPORTANCE_LOW));
        PendingIntent open=PendingIntent.getActivity(this,0,new Intent(this,Main.class),PendingIntent.FLAG_IMMUTABLE);
        PendingIntent stop=PendingIntent.getService(this,1,new Intent(this,LinkService.class).setAction("stop"),PendingIntent.FLAG_IMMUTABLE);
        PendingIntent copy=PendingIntent.getActivity(this,2,new Intent(this,QuickCopy.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),PendingIntent.FLAG_IMMUTABLE);
        Notification n=new Notification.Builder(this,channel).setSmallIcon(android.R.drawable.stat_sys_upload_done)
            .setContentTitle("Lumo · Liaison PC").setContentText("Copiez du texte puis touchez « Copier vers le PC ».")
            .addAction(new Notification.Action.Builder(null,"Copier vers le PC",copy).build())
            .setOngoing(true).setContentIntent(open).addAction(new Notification.Action.Builder(null,"Déconnecter",stop).build()).build();
        startForeground(42,n);
        return START_NOT_STICKY;
    }
}
