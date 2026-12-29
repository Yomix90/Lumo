package app.lumo;
import android.graphics.drawable.GradientDrawable;
import android.inputmethodservice.InputMethodService;
import android.view.*;
import android.view.inputmethod.*;
import android.widget.*;
import android.text.InputType;
import java.util.Locale;

/** Clavier local. Aucune lecture du champ de saisie ni communication réseau ici. */
public final class Keyboard extends InputMethodService {
    private LinearLayout pad;
    private boolean shift,numbers;
    private int dp(int v){return (int)(getResources().getDisplayMetrics().density*v);}
    @Override public boolean onEvaluateFullscreenMode(){return false;}
    @Override public View onCreateInputView(){
        pad=new LinearLayout(this);
        pad.setOrientation(LinearLayout.VERTICAL);pad.setBackgroundColor(0xffe6e8f4);
        pad.setPadding(dp(3),dp(4),dp(3),dp(6));draw();
        return pad;
    }
    @Override public void onStartInputView(EditorInfo input,boolean restarting){
        super.onStartInputView(input,restarting);shift=false;
        int kind=input.inputType&InputType.TYPE_MASK_CLASS;
        numbers=kind==InputType.TYPE_CLASS_NUMBER||kind==InputType.TYPE_CLASS_PHONE;
        if(pad!=null)draw();
    }
    private LinearLayout row(){
        LinearLayout r=new LinearLayout(this);pad.addView(r,-1,dp(getResources().getConfiguration().orientation==2?35:45));return r;
    }
    private void key(LinearLayout row,String name,float weight,Runnable action){
        TextView key=new TextView(this);
        key.setText(name);key.setTextSize(name.length()>1?13:19);key.setGravity(Gravity.CENTER);
        boolean main=name.equals("↵");
        GradientDrawable bg=new GradientDrawable();bg.setCornerRadius(dp(8));bg.setColor(main?0xff5846ed:weight>1?0xffd2d5eb:0xffffffff);
        key.setBackground(bg);key.setTextColor(main?0xffffffff:0xff202345);
        key.setOnClickListener(v->action.run());
        key.setOnTouchListener((v,e)->{v.setAlpha(e.getAction()==MotionEvent.ACTION_DOWN?.55f:1);return false;});
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(0,-1,weight);lp.setMargins(dp(2),dp(3),dp(2),dp(3));row.addView(key,lp);
    }
    private void type(String s){
        InputConnection c=getCurrentInputConnection();
        if(c!=null)c.commitText(s,1);
        if(shift){shift=false;draw();}
    }
    private void letters(LinearLayout row,String chars){
        for(char ch:chars.toCharArray()){
            String s=String.valueOf(ch);String label=shift?s.toUpperCase(Locale.FRANCE):s;
            key(row,label,1,()->type(label));
        }
    }
    private void draw(){
        pad.removeAllViews();
        letters(row(),"1234567890");
        letters(row(),numbers?"@#%&*-+()/":"azertyuiop");
        letters(row(),numbers?"€$=<>_[]{}":"qsdfghjklm");
        LinearLayout third=row();
        if(!numbers)key(third,shift?"⇧ •":"⇧",1.5f,()->{shift=!shift;draw();});
        letters(third,numbers?"!?;:\"'\\|~":"wxcvbn'");
        key(third,"⌫",1.5f,()->sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL));
        LinearLayout accents=row();
        letters(accents,numbers?"^°§£¥•÷×":"éèàçùêâô");
        key(accents,"Coller",2,()->{
            InputConnection c=getCurrentInputConnection();
            if(c!=null)c.performContextMenuAction(android.R.id.paste);
        });
        LinearLayout last=row();
        key(last,numbers?"ABC":"?123",1.6f,()->{numbers=!numbers;shift=false;draw();});
        key(last,"Clavier",1.9f,()->getSystemService(InputMethodManager.class).showInputMethodPicker());
        key(last,",",1,()->type(","));
        key(last,"Espace",3.3f,()->type(" "));
        key(last,".",1,()->type("."));
        key(last,"↵",1.5f,()->{if(!sendDefaultEditorAction(true))sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER);});
    }
}
