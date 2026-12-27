# Renders the pages in headless Chromium with a fake WebView2 bridge (not Windows, not WebView2).
import pathlib, json, sys
from playwright.sync_api import sync_playwright
root=pathlib.Path(__file__).resolve().parent.parent/'ui'; out=pathlib.Path(sys.argv[1]); out.mkdir(exist_ok=True)
MOCK="""window.__sent=[];const L=[];window.chrome={webview:{postMessage:m=>__sent.push(m),addEventListener:(t,f)=>L.push(f)}};window.__push=d=>L.forEach(f=>f({data:d}));"""
link=lambda t:{'title':t,'url':'https://example.org/'+t,'time':0,'read':False}
data={'t':'data','view':'home','isPrivate':False,'startup':False,'blocked':'','notes':'hi','tabs':[{'id':1,'title':''}],
 'settings':{'lang':'en','wallpaper':'starfall','customFile':'','accent':'#9db4ff','motion':True,'engine':'ddg','httpsOnly':True,'history':True,'restore':True,'rememberClosed':True,'autoMini':False},
 'sources':['Brave','Google Chrome','Firefox'],'importing':False,'importResult':'','rules':123456,'updating':False,
 'bookmarks':[link('one')],'history':[link('two')],'reading':[link('three')],'shortcuts':[link('YouTube'),link('GitHub')],'groups':[{'name':'work','pages':[link('a')]}]}
errors=[]
with sync_playwright() as p:
    b=p.chromium.launch(); pg=b.new_page(viewport={'width':1200,'height':700}); pg.add_init_script(MOCK)
    pg.on('pageerror',lambda e:errors.append(str(e))); pg.on('console',lambda m:m.type=='error' and errors.append(m.text))
    pg.goto((root/'app.html').as_uri())
    for w in ['starfall','sakura','rain','sea']:
        data['settings']['wallpaper']=w; data['view']='home'; pg.evaluate('d=>__push(d)',data); pg.wait_for_timeout(700); pg.screenshot(path=str(out/(w+'.png')))
    for v in ['bookmarks','history','reading','notes','groups','commands','import','settings','blocked']:
        data['view']=v; data['settings']['lang']='de' if v=='settings' else 'en'; pg.evaluate('d=>__push(d)',data); pg.wait_for_timeout(100)
        assert pg.is_visible('#panel'),v
        if v in('settings','commands','import','bookmarks'): pg.screenshot(path=str(out/(v+'.png')))
    pg2=b.new_page(viewport={'width':1100,'height':90}); pg2.add_init_script(MOCK); pg2.on('pageerror',lambda e:errors.append(str(e))); pg2.goto((root/'bar.html').as_uri())
    pg2.evaluate('d=>__push(d)',{'t':'state','lang':'en','accent':'#9db4ff','active':2,'url':'https://example.org/','isPrivate':False,'loading':False,'adblock':True,'shielded':True,'blocked':23,'canBack':True,'canForward':False,'bookmarked':True,'secure':True,'web':True,'suggestions':[link('x')],
      'tabs':[{'id':1,'title':'Pinned','pinned':True},{'id':2,'title':'<img src=x onerror=alert(1)> Example page'},{'id':3,'title':'','isPrivate':True}]})
    pg2.screenshot(path=str(out/'bar.png')); pg2.click('#shield'); assert any(m['c']=='shield' for m in pg2.evaluate('__sent')); pg2.click('#add'); assert any(m['c']=='newtab' for m in pg2.evaluate('__sent'))
    assert pg2.locator('#tabs img').count()==0
    b.close()
print('errors:',errors)
