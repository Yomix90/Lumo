package app.lumo;
import android.app.*;
import android.content.*;
import android.graphics.*;
import android.hardware.Camera;
import android.os.Bundle;
import android.view.*;
import android.widget.*;
import java.util.*;
import java.util.concurrent.*;
import java.io.InputStream;

@SuppressWarnings("deprecation")
public final class Scan extends Activity implements TextureView.SurfaceTextureListener {
    private Camera camera;
    private TextureView surface;
    private TextView status;
    private final ExecutorService worker=Executors.newSingleThreadExecutor();
    private boolean visible,finished,pending;
    private int dp(int x){return (int)(x*getResources().getDisplayMetrics().density);}
    @Override public void onCreate(Bundle state){
        super.onCreate(state);
        FrameLayout layout=new FrameLayout(this);
        layout.setBackgroundColor(0xff17182c);
        surface=new TextureView(this);
        surface.setSurfaceTextureListener(this);
        layout.addView(surface);
        LinearLayout panel=new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setGravity(Gravity.CENTER);
        panel.setPadding(dp(18),dp(20),dp(18),dp(44));
        panel.setBackgroundColor(0xee17182c);
        status=new TextView(this);status.setTextColor(Color.WHITE);status.setTextSize(17);
        status.setGravity(Gravity.CENTER);
        status.setText("Cadrez le QR code affiché sur votre PC.");
        panel.addView(status);
        LinearLayout row=new LinearLayout(this);
        Button back=new Button(this);back.setText("Annuler");back.setOnClickListener(v->finish());
        Button image=new Button(this);image.setText("Choisir une image");image.setOnClickListener(v->{
            try{startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE),3);}
            catch(Exception e){status.setText("Sélection d’image indisponible.");}
        });
        row.addView(back);row.addView(image);panel.addView(row);
        layout.addView(panel,new FrameLayout.LayoutParams(-1,-2,Gravity.BOTTOM));
        setContentView(layout);
        if(checkSelfPermission(android.Manifest.permission.CAMERA)!=0)
            requestPermissions(new String[]{android.Manifest.permission.CAMERA},17);
    }
    public void onRequestPermissionsResult(int req,String[] names,int[] results){super.onRequestPermissionsResult(req,names,results);open();}
    protected void onResume(){super.onResume();visible=true;open();}
    protected void onPause(){visible=false;release();super.onPause();}
    protected void onDestroy(){worker.shutdownNow();super.onDestroy();}
    public void onSurfaceTextureAvailable(SurfaceTexture s,int w,int h){open();}
    public boolean onSurfaceTextureDestroyed(SurfaceTexture s){release();return true;}
    public void onSurfaceTextureSizeChanged(SurfaceTexture s,int w,int h){}
    public void onSurfaceTextureUpdated(SurfaceTexture s){}
    private void release(){if(camera!=null){try{camera.setPreviewCallback(null);camera.stopPreview();}catch(Exception ignored){}camera.release();camera=null;}}
    private void open(){
        if(camera!=null||!visible||!surface.isAvailable()||finished)return;
        if(checkSelfPermission(android.Manifest.permission.CAMERA)!=0){
            status.setText("Autorisez la caméra ou choisissez une image du QR code.");return;
        }
        try{
            camera=Camera.open();
            Camera.Parameters p=camera.getParameters();
            Camera.Size sz=Collections.min(p.getSupportedPreviewSizes(),Comparator.comparingInt(s->Math.abs(s.width-1280)+Math.abs(s.height-720)));
            p.setPreviewSize(sz.width,sz.height);p.setPreviewFormat(ImageFormat.NV21);
            if(p.getSupportedFocusModes().contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE))
                p.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE);
            camera.setParameters(p);
            camera.setDisplayOrientation(90);
            camera.setPreviewTexture(surface.getSurfaceTexture());
            float r=(float)sz.height*surface.getHeight()/(sz.width*surface.getWidth());
            Matrix matrix=new Matrix();matrix.setScale(Math.max(1,r),Math.max(1,1/r),surface.getWidth()/2f,surface.getHeight()/2f);
            surface.setTransform(matrix);
            camera.startPreview();
            status.setText("Cadrez le QR code affiché sur votre PC.");
            frame();
        }catch(Exception e){release();status.setText("Caméra indisponible. Choisissez une image ou utilisez l’adresse du PC.");}
    }
    private void frame(){
        if(camera==null||finished||pending||!visible)return;
        camera.setOneShotPreviewCallback((bytes,c)->{
            if(c!=camera||finished||pending||bytes==null)return;
            Camera.Size s=c.getParameters().getPreviewSize();
            worker.execute(()->{
                String value=Main.decode(bytes,s.width,s.height);
                runOnUiThread(()->{
                    if(!visible||finished||pending)return;
                    if(value!=null)success(value);else surface.postDelayed(this::frame,130);
                });
            });
        });
    }
    private void success(String value){
        if(finished||isDestroyed()||isFinishing())return;
        finished=true;setResult(RESULT_OK,new Intent().putExtra("qr",value));finish();
    }
    protected void onActivityResult(int req,int res,Intent data){
        super.onActivityResult(req,res,data);
        if(req!=3||res!=RESULT_OK||data==null||data.getData()==null)return;
        pending=true;
        worker.execute(()->{
            String code=null;
            try{
                BitmapFactory.Options opt=new BitmapFactory.Options();opt.inJustDecodeBounds=true;
                try(InputStream in=getContentResolver().openInputStream(data.getData())){BitmapFactory.decodeStream(in,null,opt);}
                opt.inJustDecodeBounds=false;opt.inSampleSize=1;
                while(Math.max(opt.outWidth,opt.outHeight)/opt.inSampleSize>1800)opt.inSampleSize*=2;
                try(InputStream in=getContentResolver().openInputStream(data.getData())){
                    Bitmap b=BitmapFactory.decodeStream(in,null,opt);
                    int w=b.getWidth(),h=b.getHeight();int[] line=new int[w];byte[] y=new byte[w*h];
                    for(int j=0;j<h;j++){b.getPixels(line,0,w,0,j,w,1);for(int i=0;i<w;i++)y[j*w+i]=(byte)Color.green(line[i]);}
                    b.recycle();code=Main.decode(y,w,h);
                }
            }catch(Exception ignored){}
            String value=code;
            runOnUiThread(()->{pending=false;if(value!=null)success(value);else{status.setText("Aucun QR code Lumo détecté.");frame();}});
        });
    }
}
