"""Disposable GitHub-hosted Windows only. No package artifacts or user data."""
import ctypes as C
from ctypes import wintypes as W
from datetime import datetime, timedelta, timezone
import hashlib, json, os, re, shutil, socketserver, sqlite3, ssl, subprocess, tempfile, threading, time, winreg
from pathlib import Path

assert os.name == 'nt' and os.environ.get('GITHUB_ACTIONS') == 'true' and os.environ.get('RUNNER_ENVIRONMENT') == 'github-hosted'
assert not any(k in os.environ for k in ('GH_TOKEN','GITHUB_TOKEN','TARKOV_STATS_APP_TOKEN'))
case=os.environ['QA_CASE']
assert case in {'preflight','upgrade-standard','upgrade-separate','confirm','decline','decline-ru','capacity','policy-broken'}
setup_ru=case=='decline-ru'
root=Path(tempfile.mkdtemp(prefix='TarkovStatsSynthetic062-',dir=os.environ['RUNNER_TEMP']))
candidate=Path(os.environ['RUNNER_TEMP'])/'candidate-062'
next_dir=Path(os.environ['RUNNER_TEMP'])/'synthetic-next-063'
upgrade=case.startswith('upgrade-')
app=Path(os.environ['LOCALAPPDATA'])/'Programs'/'Tarkov Stats' if case!='upgrade-separate' else root/'installed app'
data=Path(os.environ['LOCALAPPDATA'])/'TarkovStatsApp'
assert not app.exists() and not data.exists(),'Refuse nonempty installation/profile'
logs=root/'game'/'Logs';logs.mkdir(parents=True)
marker=logs/'qa-original-log.txt';marker.write_bytes(b'Synthetic disposable test log; keep unchanged.\n')
exe=app/'tarkov-stats-app.exe'
system_curl=Path(os.environ['SystemRoot'])/'System32'/'curl.exe'
HK=winreg.HKEY_CURRENT_USER
KEY=r'Software\TarkovStatsApp'
UNINST=r'Software\Microsoft\Windows\CurrentVersion\Uninstall\TarkovStatsApp_is1'
SETUP='TarkovStatsSetup.exe'
V7='AggregateExchangeV7'
LEGACY_V6='AggregateExchangeV6'
OLD_SHA='ff9c2a1c51acc3188dfa885a2974cacb99a3d2333a7d97322d531a3850292cb1'
OLD_EXE_SHA='52b95a6c88bdb714426d2a434a262767b62ac06eb9493443205e4712f8de37f5'
LATE_URL='https://github.com/Namsr/tarkov-stats-app/releases/download/v0.6.3/TarkovStatsSetup.exe'
API='https://api.github.com/repos/Namsr/tarkov-stats-app/releases/latest'
API_PATH='/repos/Namsr/tarkov-stats-app/releases/latest'
NEXT_PATH='/Namsr/tarkov-stats-app/releases/download/v0.6.3/TarkovStatsSetup.exe'
source=Path('source').resolve()
assert subprocess.check_output(['git','-C',str(source),'rev-parse','HEAD'],text=True).strip()==os.environ['APP_REVISION']
assert subprocess.check_output(['git','-C',str(source),'rev-parse','HEAD^{tree}'],text=True).strip()==os.environ['APP_TREE']
assert not subprocess.check_output(['git','-C',str(source),'status','--porcelain'],text=True).strip()
def digest(path):
    sha=hashlib.sha256()
    with open(path,'rb') as f:
        for chunk in iter(lambda:f.read(1048576),b''):sha.update(chunk)
    return sha.hexdigest()
def reg(key,name,missing=None):
    try:
        with winreg.OpenKey(HK,key) as k:return winreg.QueryValueEx(k,name)[0]
    except FileNotFoundError:return missing
def set_flags(flags):
    with winreg.OpenKey(HK,KEY,0,winreg.KEY_SET_VALUE) as k:
        for name,value in flags.items(): winreg.SetValueEx(k,name,0,winreg.REG_DWORD,value)
try:
    with winreg.OpenKey(HK,KEY):raise AssertionError('Refuse existing registry key')
except FileNotFoundError:pass

candidate_setup=candidate/SETUP
candidate_sha=digest(candidate_setup) if case!='preflight' else None
candidate_binary=digest(candidate/'tarkov-stats-app.exe') if case!='preflight' else None
next_setup=next_dir/SETUP
next_sha=digest(next_setup) if upgrade else None
next_binary=digest(next_dir/'tarkov-stats-app.exe') if upgrade else None
log_hash=digest(marker)
old=root/'old-061.exe'
if upgrade:
    subprocess.run([str(system_curl),'-q','--silent','--fail','--location','--max-redirs','4','--proto','=https','--proto-redir','=https',
                     '--max-time','90','--max-filesize','6000000','--output',str(old),
                     'https://github.com/Namsr/tarkov-stats-app/releases/download/v0.6.1/TarkovStatsSetup.exe'],check=True,timeout=100)
    assert digest(old)==OLD_SHA
    print('PASS downloaded official 0.6.1 with pinned hash.',flush=True)

# The case never forwards traffic. CONNECT terminates in an ephemeral, locally
# trusted QA TLS endpoint in this hosted VM, not production or any external host.
openssl=shutil.which('openssl.exe') or r'C:\Program Files\Git\usr\bin\openssl.exe'
assert Path(openssl).is_file()
ca_cert=root/'qa-endpoint-trust.pem';ca_key=root/'qa-endpoint-key.pem'
# Trust only a one-day self-signed endpoint certificate on this disposable VM.
# Direct trust avoids any dependency on network certificate revocation services.
leaf_cert=ca_cert;leaf_key=ca_key
def openssl_run(args):
    p=subprocess.run([openssl,*args],cwd=root,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=40)
    assert p.returncode==0,'Ephemeral TLS certificate generation failed'
openssl_run(['req','-x509','-newkey','rsa:2048','-nodes','-days','1','-sha256','-subj','/CN=api.github.com',
             '-addext','basicConstraints=critical,CA:TRUE',
             '-addext','keyUsage=critical,digitalSignature,keyEncipherment,keyCertSign,cRLSign',
             '-addext','extendedKeyUsage=serverAuth',
             '-addext','subjectAltName=DNS:api.github.com,DNS:github.com,DNS:tarkovstats.ru',
             '-keyout',str(ca_key),'-out',str(ca_cert)])
thumb=hashlib.sha1(ssl.PEM_cert_to_DER_cert(ca_cert.read_text(encoding='ascii'))).hexdigest()

class Mock:
    def __init__(self):
        self.lock=threading.Lock();self.app_requests=[];self.packets=[];self.errors=[];self.known={};self.downloads=0;self.privacy=[];self.capacity_keys=[]
        self.meta={'tag_name':'v0.6.3' if upgrade else 'v0.6.1','draft':False,'prerelease':False,'assets':[]}
        if upgrade:self.meta['assets']=[{'name':SETUP,'size':next_setup.stat().st_size,'digest':'sha256:'+next_sha,'browser_download_url':LATE_URL,'state':'uploaded'}]
    def counts(self):
        with self.lock:return list(self.app_requests),list(self.packets),self.downloads,list(self.errors)
mock=Mock()
tls=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER);tls.minimum_version=ssl.TLSVersion.TLSv1_2
tls.load_cert_chain(str(leaf_cert),str(leaf_key))
def http_read(conn,body=True):
    f=conn.makefile('rb')
    try:
        line=f.readline(8192)
        assert line.endswith(b'\r\n')
        parts=line.decode('ascii').strip().split(' ')
        assert len(parts)==3
        headers={}
        total=len(line)
        for _ in range(100):
            line=f.readline(8192);total+=len(line);assert total<32768 and line
            if line==b'\r\n':break
            key,sep,val=line.partition(b':');assert sep
            headers[key.decode('ascii').lower()]=val.decode('latin1').strip()
        else:raise AssertionError('header count')
        n=int(headers.get('content-length','0'))
        assert 0<=n<=524288
        data=f.read(n) if body else b''
        if body:assert len(data)==n
        return parts,headers,data
    finally:f.close()
def response(conn,status,data=b'',content='application/json',stream=False,retry=None):
    code={200:'OK',204:'No Content',400:'Bad Request',401:'Unauthorized',404:'Not Found',409:'Conflict',410:'Gone',422:'Invalid',429:'Too Many Requests',502:'Bad Gateway',503:'Service Unavailable'}[status]
    size=data.stat().st_size if stream else len(data)
    retry_header=f'Retry-After: {retry}\r\n' if retry is not None else ''
    conn.sendall(f'HTTP/1.1 {status} {code}\r\nContent-Length: {size}\r\nContent-Type: {content}\r\n{retry_header}Connection: close\r\n\r\n'.encode('ascii'))
    if stream:
        with open(data,'rb') as f:
            while True:
                block=f.read(32768)
                if not block:break
                conn.sendall(block);time.sleep(.035)
    elif data:conn.sendall(data)
class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        s=self.request;s.settimeout(35)
        try:
            parts,_,_=http_read(s,False);method,target,_=parts
            if method!='CONNECT' or target.lower() not in {'api.github.com:443','github.com:443','tarkovstats.ru:443'}:
                response(s,502);return
            s.sendall(b'HTTP/1.1 200 Connection Established\r\n\r\n')
            with tls.wrap_socket(s,server_side=True) as secure:
                parts,headers,body=http_read(secure);method,path,_=parts
                host=target.split(':')[0].lower()
                if host=='api.github.com' and method=='GET' and path==API_PATH:
                    response(secure,200,json.dumps(mock.meta,separators=(',',':')).encode());return
                if host=='github.com' and method=='GET' and path==NEXT_PATH and upgrade:
                    with mock.lock:mock.downloads+=1
                    response(secure,200,next_setup,content='application/octet-stream',stream=True);return
                if host=='tarkovstats.ru' and method=='POST' and path in {'/api/app/v3/register','/api/app/v3/raids','/api/app/v3/activity','/api/app/v3/privacy/confirm'}:
                    token=headers.get('authorization','');match=re.fullmatch(r'Bearer ([0-9a-f]{32})\.([0-9a-f]{64})',token)
                    assert match and headers.get('content-type','')=='application/json'
                    payload=json.loads(body);assert payload['version']==3
                    assert not any(x in body for x in [b'PRIVATE_SYNTHETIC',b'qa-old',b'qa-new',b'qa-capacity',b'started_at',b'ended_at',b'nickname',b'raw_ocr'])
                    kind='privacy' if path.endswith('/privacy/confirm') else path.rsplit('/',1)[1]
                    with mock.lock:
                        ident,secret=match.groups()
                        if kind=='privacy':
                            assert mock.known.get(ident)==secret
                            assert set(payload)=={'version','case','purpose'}
                            assert re.fullmatch('[0-9a-f]{64}',payload['case'])
                            assert payload['purpose'] in {'review','correction','revoke','erase'}
                            if payload['purpose'] in {'revoke','erase'}:
                                with sqlite3.connect((data/'journal.db').as_uri()+'?mode=ro',uri=True) as db:
                                    assert db.execute('SELECT state FROM share_choice').fetchone()[0]==0
                                assert reg(KEY,V7,None)=='off'
                            mock.privacy.append((payload['case'],payload['purpose']))
                            status=204 if (payload['case'],payload['purpose']) in {('a'*64,'correction'),('c'*64,'revoke'),('e'*64,'erase')} else 410
                            response(secure,status);return
                        mock.app_requests.append(kind)
                        if kind=='register':
                            assert set(payload)=={'version'}
                            if case=='capacity':
                                mock.capacity_keys.append((ident,secret,time.monotonic()))
                                if len(mock.capacity_keys)<=2:
                                    response(secure,429 if len(mock.capacity_keys)==1 else 503,retry=30);return
                            if ident in mock.known:assert mock.known[ident]==secret
                            mock.known[ident]=secret
                        else:
                            assert mock.known.get(ident)==secret
                            if kind=='activity':assert set(payload)=={'version'}
                            else:
                                assert set(payload)=={'version','raids'} and 1<=len(payload['raids'])<=25
                                for raid in payload['raids']:
                                    assert re.fullmatch('[0-9a-f]{64}',raid['id']) and raid['revision']>=1
                                    assert raid['quality']['app']==[0,6,2]
                                    mock.packets.append(raid)
                    response(secure,204);return
                response(secure,404)
        except (BrokenPipeError,ConnectionResetError):
            return
        except Exception as e:
            # Do not log request content, tokens, certificate keys or full paths.
            with mock.lock:mock.errors.append(type(e).__name__)
class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address=True
    daemon_threads=True
server=Server(('127.0.0.1',0),Handler)
threading.Thread(target=server.serve_forever,daemon=True).start()
proxy=f'http://127.0.0.1:{server.server_address[1]}'
env={k:v for k,v in os.environ.items() if not any(t in k.upper() for t in ('TOKEN','PASSWORD','PROXY','SSLKEYLOG','CURL_CA_BUNDLE','SSL_CERT_FILE','SSL_CERT_DIR'))}
env['HTTPS_PROXY']=proxy;env['HTTP_PROXY']=proxy;env['NO_PROXY']=''
cert_installed=False;fw_installed=False;fw_name='TarkovStats-Synthetic-QA-Curl'
def ps(code):
    p=subprocess.run(['pwsh','-NoProfile','-NonInteractive','-Command',code],stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=60)
    assert p.returncode==0,'Disposable VM configuration failed: '+p.stderr.decode('utf-8','replace')[-350:]
def blocked_app_setup():
    global cert_installed,fw_installed
    # CurrentUser Root can trigger a modal trust prompt even with certutil -f.
    # This is an administrative, disposable GitHub-hosted machine, not a user PC.
    ps("$ErrorActionPreference='Stop'; Import-Certificate -FilePath '"+str(ca_cert)+"' -CertStoreLocation Cert:\\LocalMachine\\Root | Out-Null")
    cert_installed=True
    print('Disposable runner LocalMachine trust installed (removed in finally).',flush=True)
    # Block the exact system curl binary's non-loopback routes on this disposable
    # VM. Only this process-scoped proxy can serve synthetic HTTPS; no hosts/DNS changes.
    ps("$ErrorActionPreference='Stop'; New-NetFirewallRule -DisplayName '"+fw_name+"' -Direction Outbound -Action Block -Program '"+str(system_curl)+"' -RemoteAddress Internet -Profile Any | Out-Null")
    fw_installed=True
    ps("$r=Get-NetFirewallRule -DisplayName '"+fw_name+"' -ErrorAction Stop; if ($r.Enabled -ne 'True' -or $r.Action -ne 'Block') { throw 'Synthetic curl block not active' }")
    out=subprocess.check_output([str(system_curl),'-q','--silent','--show-error','--fail','--proto','=https','--max-time','15',API],env=env,timeout=25)
    assert json.loads(out)==mock.meta,'HTTPS endpoint not locally trusted/served'
    print('PASS exact system curl verified local synthetic HTTPS using ephemeral runner-only CA (no insecure flags).',flush=True)

u=C.WinDLL('user32',use_last_error=True); k=C.WinDLL('kernel32',use_last_error=True)
CB=C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
u.EnumWindows.argtypes=(CB,W.LPARAM);u.EnumChildWindows.argtypes=(W.HWND,CB,W.LPARAM)
u.GetWindowThreadProcessId.argtypes=(W.HWND,C.POINTER(W.DWORD));u.GetDlgCtrlID.argtypes=(W.HWND,)
u.GetClassNameW.argtypes=(W.HWND,W.LPWSTR,C.c_int)
u.GetWindowTextW.argtypes=(W.HWND,W.LPWSTR,C.c_int)
u.IsWindowVisible.argtypes=(W.HWND,);u.IsWindowEnabled.argtypes=(W.HWND,)
u.PostMessageW.argtypes=(W.HWND,W.UINT,W.WPARAM,W.LPARAM)
u.SendMessageTimeoutW.argtypes=(W.HWND,W.UINT,W.WPARAM,W.LPARAM,W.UINT,W.UINT,C.POINTER(C.c_size_t));u.SendMessageTimeoutW.restype=W.LPARAM
k.OpenProcess.argtypes=(W.DWORD,W.BOOL,W.DWORD);k.OpenProcess.restype=W.HANDLE
k.QueryFullProcessImageNameW.argtypes=(W.HANDLE,W.DWORD,W.LPWSTR,C.POINTER(W.DWORD));k.CloseHandle.argtypes=(W.HANDLE,)
def windows(top=None):
    vals=[]
    @CB
    def callback(w,l):vals.append(w);return True
    if top:u.EnumChildWindows(top,callback,0)
    else:u.EnumWindows(callback,0)
    return vals
def pid(h):
    value=W.DWORD();u.GetWindowThreadProcessId(h,C.byref(value));return value.value
def classname(h):
    b=C.create_unicode_buffer(256);u.GetClassNameW(h,b,len(b));return b.value
def title(h):
    b=C.create_unicode_buffer(300);u.GetWindowTextW(h,b,len(b));return b.value
def label(h):
    b=C.create_unicode_buffer(300);result=C.c_size_t()
    u.SendMessageTimeoutW(h,0x0d,len(b),C.addressof(b),2,200,C.byref(result));return b.value
def processpath(p):
    handle=k.OpenProcess(0x1000,False,p)
    if not handle:return None
    try:
        b=C.create_unicode_buffer(32768);n=W.DWORD(len(b))
        return Path(b.value) if k.QueryFullProcessImageNameW(handle,0,b,C.byref(n)) else None
    finally:k.CloseHandle(handle)
def wait(fn,seconds,description):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        res=fn()
        if res:return res
        time.sleep(.025)
    raise AssertionError('Timed out: '+description)



def checkbox(h):
    value=C.c_size_t()
    assert u.SendMessageTimeoutW(h,0xF0,0,0,2,500,C.byref(value))
    return value.value
def click(h):
    assert u.PostMessageW(h,0xF5,0,0)
def control(h,id):
    return next((c for c in windows(h) if u.GetDlgCtrlID(c)==id and u.IsWindowVisible(c)),None)
def app_windows():
    return [w for w in windows() if classname(w)=='TarkovStatsJournalV3' and u.IsWindowVisible(w) and processpath(pid(w))==exe]
def ensure_app():
    matches=app_windows()
    if matches:return matches[0]
    subprocess.Popen([str(exe),'--logs',str(logs),'--lang','ru' if setup_ru else 'en'],cwd=app,env=env)
    return wait(lambda:app_windows()[0] if app_windows() else None,45,'native app window')
def read_long(h):
    result=C.c_size_t();assert u.SendMessageTimeoutW(h,0xE,0,0,2,1000,C.byref(result));n=result.value
    b=C.create_unicode_buffer(n+1);assert u.SendMessageTimeoutW(h,0xD,n+1,C.addressof(b),2,2000,C.byref(result));assert result.value==n
    return b.value
def policy_check(w):
    caption='Политика приватности' if setup_ru else 'Privacy notice'
    buttons=[c for c in windows(w) if u.IsWindowVisible(c) and caption in label(c)]
    assert len(buttons)==1
    click(buttons[0])
    h=wait(lambda:next((h for h in windows() if h!=w and u.IsWindowVisible(h) and caption in title(h)),None),15,'offline privacy modal')
    memo=wait(lambda:next((c for c in windows(h) if u.IsWindowVisible(c) and 'Memo' in classname(c)),None),10,'privacy text')
    text=read_long(memo);src=(source/'PRIVACY.md').read_text(encoding='utf-8')
    ru_at=src.index('## Русский')
    expected=(src[ru_at:] if setup_ru else src[:ru_at]).replace('**','').replace('## ','').replace('# ','')
    norm=lambda x:x.replace('\r\n','\n').rstrip()
    assert norm(text)==norm(expected)
    assert reg(KEY,V7,None) is None,'reading privacy policy granted consent'
    close=next(c for c in windows(h) if u.IsWindowVisible(c) and label(c).strip()==('Закрыть' if setup_ru else 'Close'))
    click(close);wait(lambda:not u.IsWindowVisible(h),10,'privacy dialog close')
    print('PASS exact embedded', 'Russian' if setup_ru else 'English', 'privacy notice available before consent, no registration choice written.',flush=True)
def setup_interactive(allow):
    p=subprocess.Popen([str(candidate_setup),'/SP-','/LANG='+('russian' if setup_ru else 'english'),'/DIR='+str(app),'/LOGSPATH='+str(logs),'/MERGETASKS=!watchgame','/NORESTART','/SUPPRESSMSGBOXES'],cwd=root,env=env)
    reviewed=False;deadline=time.monotonic()+120
    while p.poll() is None and time.monotonic()<deadline:
        roots=[w for w in windows() if classname(w)=='TWizardForm' and u.IsWindowVisible(w) and 'Tarkov Stats' in title(w)]
        if roots:
            w=roots[0];children=windows(w)
            boxes=[c for c in children if u.IsWindowVisible(c) and 'CheckBox' in classname(c) and ('Делиться статистикой рейдов и активности' if setup_ru else 'Share raid and activity statistics') in label(c)]
            if boxes and not reviewed:
                share=boxes[0];assert checkbox(share)==1
                policy_check(w)
                recognition=[c for c in children if u.IsWindowVisible(c) and 'CheckBox' in classname(c) and ('Распознавать данные рейда' if setup_ru else 'Read raid data') in label(c)]
                assert len(recognition)==1
                if checkbox(recognition[0]):click(recognition[0]);wait(lambda:checkbox(recognition[0])==0,5,'OCR disabled in synthetic setup')
                # A checked default is preference only. Both real explicit actions
                # must exist, generic Next must not be visible on this page.
                chooser_allow='Разрешить отправку' if setup_ru else 'Allow sharing'
                chooser_keep='Оставить локально' if setup_ru else 'Keep local'
                buttons=[c for c in children if u.IsWindowVisible(c) and u.IsWindowEnabled(c)]
                positive=next(c for c in buttons if label(c).replace('&','').strip()==chooser_allow)
                negative=next(c for c in buttons if label(c).replace('&','').strip()==chooser_keep)
                assert not any(label(c).replace('&','').strip() in {'Next','Next >','Далее','Далее >'} for c in buttons)
                assert checkbox(share)==1
                assert reg(KEY,V7,None) is None
                assert_no_app_requests()
                reviewed=True
                if case=='policy-broken':
                    # Exact setup package, disposable hosted VM only. Tamper
                    # the extracted notice *after* initial visual disclosure,
                    # before Allow; embedded original still exists in installer.
                    tmp=Path(os.environ['TEMP'])
                    original=(source/'PRIVACY.md').read_bytes()
                    candidates=[p for p in tmp.glob('is-*/TarkovStats-Privacy-Notice.md') if p.is_file() and p.read_bytes()==original]
                    assert len(candidates)==1,'expected one exact extracted test notice'
                    candidates[0].write_bytes(original+b'\nSYNTHETIC_TAMPER_ONLY')
                    click(positive)
                    error=wait(lambda:next((h for h in windows() if h!=w and u.IsWindowVisible(h) and any('Could not open the included privacy notice' in label(c) for c in windows(h))),None),10,'privacy failure dialog')
                    ok=wait(lambda:next((c for c in windows(error) if u.IsWindowVisible(c) and u.IsWindowEnabled(c) and label(c).strip()=='OK'),None),10,'policy failure acknowledgement')
                    click(ok);wait(lambda:not u.IsWindowVisible(error),10,'failure modal closed')
                    assert not u.IsWindowEnabled(positive) and u.IsWindowEnabled(negative)
                    assert reg(KEY,V7,None) is None
                    assert_no_app_requests()
                    print('PASS exact extracted privacy hash tamper disables Allow and leaves Keep local; no grant/request.',flush=True)
                click(positive if allow else negative)
                print('PASS both explicit choices visible, generic Next hidden, default checked had no authority; chose', chooser_allow if allow else chooser_keep,flush=True)
                time.sleep(.25)
                continue
            nxt=[c for c in children if u.IsWindowVisible(c) and u.IsWindowEnabled(c) and 'Button' in classname(c) and label(c).replace('&','').strip() in {'Next','Next >','Install','Finish','Далее','Далее >','Установить','Завершить'}]
            if nxt:
                click(nxt[0]);time.sleep(.25)
        time.sleep(.15)
    assert reviewed,'never saw actual consent page'
    assert p.wait(timeout=30)==0,'interactive installer failed'
    assert reg(UNINST,'DisplayVersion')=='0.6.2'
    value=reg(KEY,V7,None);assert isinstance(value,str),value
    assert (value=='on' or value.startswith('accept:')) if allow else value in ('off','decline')
    print('PASS actual candidate installed, explicit choice persisted.',flush=True)
def seed_row(id,age_seconds,combat=True):
    start=datetime.now(timezone.utc)-timedelta(seconds=age_seconds)
    end=start+timedelta(minutes=12)
    with sqlite3.connect(data/'journal.db',timeout=15) as db:
        db.execute('pragma busy_timeout=10000')
        db.execute('insert into raids(id,map,started_at,ended_at,reconnects,fast_reconnects) values(?,?,?,?,?,?)',
                   (id,'woods',start.isoformat(),end.isoformat(),0,0))
        if combat:
            db.execute('insert into raid_combat(id,data) values(?,?)',(id,json.dumps({'victims':[],'kills':0,'killer':'PRIVATE_SYNTHETIC'})))
            db.execute('insert into raid_screen(id,role,seconds) values(?,?,?)',(id,'pmc',720))
            db.execute('insert into raid_metrics(id,mode,reconnects) values(?,?,?)',(id,'Regular',0))
            db.execute('insert into outcomes(id,outcome) values(?,?)',(id,'survived'))
query='select id,map,started_at,ended_at,reconnects,fast_reconnects from raids order by id'
def journal_rows():
    with sqlite3.connect((data/'journal.db').as_uri()+'?mode=ro',uri=True,timeout=15) as db:
        assert db.execute('pragma integrity_check').fetchone()==('ok',)
        return db.execute(query).fetchall()
def sharing_state():
    with sqlite3.connect((data/'journal.db').as_uri()+'?mode=ro',uri=True,timeout=10) as db:return db.execute('select state from share_choice').fetchone()[0]
def settings_switch(h):
    button=wait(lambda:control(h,108),10,'Settings button')
    click(button)
    return wait(lambda:control(h,112),10,'native sharing checkbox')
def stop_apps():
    # The fixture user and path are unique on this disposable VM. Close all exact
    # installed fixture processes (including a hidden/tray instance), not by name alone.
    path=str(exe).replace("'","''")
    code=("Get-CimInstance Win32_Process -Filter \"Name='tarkov-stats-app.exe'\" | "
          "Where-Object { $_.ExecutablePath -eq '"+path+"' } | "
          "ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }")
    subprocess.run(['pwsh','-NoProfile','-NonInteractive','-Command',code],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=30)
def assert_no_app_requests():
    req,pack,_,err=mock.counts();assert not req and not pack and not err,(req,err)
    with mock.lock:assert not mock.privacy

def app_policy(w,ru=False):
    button=wait(lambda:control(w,141),10,'native Privacy notice button')
    notice=wait(lambda:control(w,142),10,'native pre-consent disclosure')
    actual=read_long(notice)
    assert 'ID' in actual and ('без рейдов' if ru else 'even without raids') in actual
    click(button)
    caption='Политика приватности' if ru else 'Privacy notice'
    modal=wait(lambda:next((h for h in windows() if h!=w and u.IsWindowVisible(h) and title(h)==caption),None),15,'native offline app privacy notice')
    edit=wait(lambda:control(modal,143),10,'app privacy text')
    src=(source/'PRIVACY.md').read_text(encoding='utf-8');at=src.index('## Русский')
    expected=(src[at:] if ru else src[:at]).replace('**','').replace('## ','').replace('# ','')
    assert read_long(edit).replace('\r\n','\n').rstrip()==expected.rstrip()
    print('PASS exact offline Settings disclosure and', 'Russian' if ru else 'English', 'notice before any new opt-in.',flush=True)
    return modal

def close_modal(modal):
    close=wait(lambda:control(modal,2),10,'close modal')
    click(close);wait(lambda:not u.IsWindowVisible(modal),10,'modal closed')

def status_text(h):
    # Status is inherently changing while the worker runs. Do not query
    # its length and then expect the text to be the same length later.
    b=C.create_unicode_buffer(1024);result=C.c_size_t()
    if not u.SendMessageTimeoutW(h,0xD,len(b),C.addressof(b),2,500,C.byref(result)):
        return ''
    return b.value

def rights_ui(w,known,ru=False,scope='correction'):
    assert scope in {'correction','revoke','erase'}
    stop=scope in {'revoke','erase'}
    prior=mock.counts()
    with sqlite3.connect((data/'journal.db').as_uri()+'?mode=ro',uri=True) as db:
        credentials=db.execute('SELECT credential FROM share_v3').fetchall()
    local_rows=journal_rows()
    notice=app_policy(w,ru)
    # Opening and reading policy must cause no verification request.
    with mock.lock:before=list(mock.privacy)
    click(wait(lambda:control(notice,144),10,'verify request button'))
    caption='Подтверждение запроса' if ru else 'Verify privacy request'
    dialog=wait(lambda:next((h for h in windows() if h not in (w,notice) and u.IsWindowVisible(h) and title(h)==caption),None),15,'explicit request dialog')
    inp=wait(lambda:control(dialog,145),10,'request code input')
    purpose=wait(lambda:control(dialog,146),10,'request purpose')
    verify=wait(lambda:control(dialog,147),10,'verify button')
    status=wait(lambda:control(dialog,148),10,'request status')
    def send_text(value):
        b=C.create_unicode_buffer(value);result=C.c_size_t()
        assert u.SendMessageTimeoutW(inp,0xC,0,C.addressof(b),2,2000,C.byref(result))
    def choose(idx):
        result=C.c_size_t();assert u.SendMessageTimeoutW(purpose,0x14E,idx,0,2,1000,C.byref(result))
        assert result.value==idx
    send_text('invalid');click(verify)
    wait(lambda:'64' in status_text(status),10,'local malformed code refusal')
    with mock.lock:assert mock.privacy==before
    code={'correction':'a'*64,'revoke':'c'*64,'erase':'e'*64}[scope]
    send_text(code);click(verify)
    wait(lambda:'вид запроса' in status_text(status) if ru else 'Choose the request type' in status_text(status),10,'explicit purpose required')
    with mock.lock:assert mock.privacy==before
    choose({'correction':2,'revoke':3,'erase':4}[scope])
    if stop:
        # Native selection notifications normally come from a user's combo
        # click. Send the exact notification after programmatic selection.
        u.PostMessageW(dialog,0x111,146 | (1 << 16),purpose)
        wait(lambda:('Остановить обмен и подтвердить' if ru else 'Stop sharing and verify') in label(verify),10,'explicit pause and verify action label')
    click(verify)
    if known:
        wait(lambda:'Request verified' in status_text(status),35,'direct scoped verification success')
        assert 'This is not deletion' in status_text(status)
        with mock.lock:assert mock.privacy==before+[(code,scope)]
    else:
        wait(lambda:'недоступен' in status_text(status) if ru else "key is unavailable" in status_text(status),35,'missing credential remains local')
        with mock.lock:assert mock.privacy==before
    time.sleep(2);assert mock.counts()==prior
    assert sharing_state()==0
    with sqlite3.connect((data/'journal.db').as_uri()+'?mode=ro',uri=True) as db:
        assert db.execute('SELECT credential FROM share_v3').fetchall()==credentials
    assert journal_rows()==local_rows
    close_modal(dialog);close_modal(notice)
    print('PASS explicit',scope,'request:', 'durable pause before exact scoped HTTPS proof, verification is not deletion; same credential and journal, no register/raid/activity or automatic retry' if known else 'missing key produced zero requests, no new credential',flush=True)


def upgrade_case():
    subprocess.run([str(old),'/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-','/LANG=english','/DIR='+str(app),'/LOGSPATH='+str(logs),'/MERGETASKS=!watchgame'],check=True,cwd=root,env=env,timeout=140)
    assert reg(UNINST,'DisplayVersion')=='0.6.1' and digest(exe)==OLD_EXE_SHA
    set_flags({'SyncEnabled':1,'SyncConsentV3':1,'CleanupEnabled':0,'SaveRaidScreens':0,'RaidOCR':0,'CombatOCR':0,'WatchGame':0,'AutoUpdateChecks':1})
    # Prior unreleased V6 draft used a generic Next confirmation. Even its
    # strongest stored value must never grant the new V7 request authority.
    with winreg.OpenKey(HK,KEY,0,winreg.KEY_SET_VALUE) as k:
        winreg.SetValueEx(k,LEGACY_V6,0,winreg.REG_SZ,'on')
    seed_row('qa-old',86400)
    names=['LogsPath','SyncEnabled','SyncConsentV3',LEGACY_V6,'CleanupEnabled','SaveRaidScreens','RaidOCR','CombatOCR','WatchGame','AutoUpdateChecks']
    saved={n:reg(KEY,n) for n in names};rows=journal_rows();assert len(rows)==1
    assert reg(KEY,V7,None) is None
    subprocess.run([str(candidate_setup),'/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/APPUPDATE=1','/LANG=english','/DIR='+str(app),'/NOCLOSEAPPLICATIONS','/NORESTARTAPPLICATIONS'],check=True,cwd=root,env=env,timeout=140)
    assert reg(UNINST,'DisplayVersion')=='0.6.2' and digest(exe)==candidate_binary
    assert (app/'PRIVACY.md').read_bytes()==(source/'PRIVACY.md').read_bytes()
    if os.environ.get('QA_CANONICAL_NOTICE_CHECK')=='1':
        # Canonical package copies exact original build notices before the
        # synthetic next-version fixture is produced. Check installed bytes
        # before updater relaunch. No notice or QA artifacts are published.
        notice_dir=candidate/'verified-notices'
        for name,installed in [
            ('PRIVACY.md',app/'PRIVACY.md'),('LICENSE',app/'LICENSE'),
            ('THIRD_PARTY_NOTICES.md',app/'THIRD_PARTY_NOTICES.md'),
            ('Map-Thumbnails-License.md',app/'Map-Thumbnails-License.md'),
            ('Rust-Crates.txt',app/'licenses'/'Rust-Crates.txt'),
            ('COPYRIGHT-library.html',app/'licenses'/'COPYRIGHT-library.html'),
        ]:
            assert digest(installed)==digest(notice_dir/name), f'Canonical installed notice mismatch: {name}'
        print('PASS canonical installed privacy, license and dependency notices exact before update.',flush=True)
    assert journal_rows()==rows and {n:reg(KEY,n) for n in names}==saved
    assert reg(KEY,V7,None) is None
    print('PASS official 0.6.1 -> exact 0.6.2 silent upgrade, synthetic journal/preferences preserved; legacy flags do not grant sharing.',flush=True)
    w=ensure_app();oldpid=pid(w)
    switch=settings_switch(w);assert checkbox(switch)==0
    assert sharing_state()==0
    home=control(w,107)
    if home:click(home);time.sleep(.4)
    wait(lambda:control(w,180) and 'Install and restart v0.6.3' in label(control(w,180)),55,'verified synthetic v0.6.3 update arrow')
    # Return to home if the top arrow is visible from settings too.
    arrow=control(w,180);assert arrow and u.IsWindowEnabled(arrow)
    assert not list((data/'Updates').glob('Setup-*'))
    assert_no_app_requests()
    click(arrow);print('PASS native update arrow required an explicit click.',flush=True)
    modal=False;disabled=False;progress=[];package_ok=False;fresh_pid=None;deadline=time.monotonic()+140
    while time.monotonic()<deadline:
        for h in windows():
            hp=pid(h);cl=classname(h)
            if hp==oldpid and cl.lower()=='static' and title(h)=='Updating TarkovStats' and u.IsWindowVisible(h):
                modal=True
                if not u.IsWindowEnabled(w):disabled=True
                for c in windows(h):
                    if classname(c).lower()=='static':
                        txt=label(c).strip()
                        if txt.endswith('%') and txt[:-1].isdigit():
                            pct=int(txt[:-1]);assert 0<=pct<=100
                            if not progress or pct!=progress[-1]:progress.append(pct)
            if hp!=oldpid and cl=='TarkovStatsJournalV3' and u.IsWindowVisible(h) and processpath(hp)==exe:fresh_pid=hp
        if not package_ok:
            for x in (data/'Updates').glob('Setup-*.exe'):
                try:
                    if x.stat().st_size!=next_setup.stat().st_size:continue
                    assert digest(x)==next_sha;package_ok=True
                except (FileNotFoundError,PermissionError):pass
        if fresh_pid:break
        time.sleep(.009)
    assert modal and disabled and progress and progress==sorted(progress),('modal/progress',modal,disabled,progress)
    assert package_ok and fresh_pid and fresh_pid!=oldpid
    assert reg(UNINST,'DisplayVersion')=='0.6.3' and digest(exe)==next_binary
    assert journal_rows()==rows and {n:reg(KEY,n) for n in names}==saved
    assert reg(KEY,V7,None) is None and sharing_state()==0
    assert digest(marker)==log_hash and set(logs.iterdir())=={marker}
    assert not list((data/'Updates').glob('Setup-*'))
    assert_no_app_requests()
    assert mock.counts()[2]==1
    print('PASS exact 0.6.2 -> local synthetic 0.6.3 via actual HTTPS metadata/digest/verified installer, modal pause and sampled monotonic progress',progress,
          '; distinct process relaunched, synthetic journal and prefs preserved; zero contribution requests.',flush=True)

def consent_case(allow):
    setup_interactive(allow)
    assert digest(exe)==candidate_binary
    assert (app/'PRIVACY.md').read_bytes()==(source/'PRIVACY.md').read_bytes()
    w=ensure_app();switch=settings_switch(w)
    wait(lambda:checkbox(switch)==int(allow),20,'consent checkbox reflects persisted choice')
    assert sharing_state()==int(allow)
    if not allow:
        seed_row('qa-declined',0)
        time.sleep(35);assert_no_app_requests()
        assert journal_rows()
        rights_ui(w,False,setup_ru,scope='erase' if setup_ru else 'correction')
        assert_no_app_requests()
        print('PASS denied choice despite visual preselection: zero registration, activity or raid requests even after scan; journal retained.',flush=True)
        return
    if case=='capacity':
        wait(lambda:mock.counts()[0]==['register'],45,'initial temporary registration limit')
        seed_row('qa-capacity-old',86400);seed_row('qa-capacity-new',0)
        time.sleep(8);assert mock.counts()[0]==['register'] and not mock.counts()[1]
        wait(lambda:mock.counts()[0].count('register')==3,150,'429 then 503 recover to successful registration')
        with mock.lock:
            assert len(mock.capacity_keys)==3
            assert mock.capacity_keys[0][:2]==mock.capacity_keys[1][:2]==mock.capacity_keys[2][:2]
            assert min(mock.capacity_keys[i+1][2]-mock.capacity_keys[i][2] for i in range(2))>=29
        wait(lambda:len(mock.counts()[1])==1,90,'only new eligible raid after limits lift')
        req,pack,downloads,errors=mock.counts()
        assert req.count('register')==3 and req.count('raids')==1 and not errors
        assert pack[0]['stats']['kills']==0
        assert checkbox(switch)==1 and sharing_state()==1 and len(journal_rows())==2
        with sqlite3.connect((data/'journal.db').as_uri()+'?mode=ro',uri=True) as db:
            assert not db.execute("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='share_admission_stop')").fetchone()[0]
        print('PASS temporary registration429/503 honor Retry-After, recover on same key without reconsent, and send only eligible new raid. No lifetime stop.',flush=True)
        return
    wait(lambda:'register' in mock.counts()[0],45,'explicitly consented synthetic registration')
    seed_row('qa-old',86400);seed_row('qa-new',0)
    wait(lambda:len(mock.counts()[1])==1,85,'one consented new raid over HTTPS')
    req,pack,downloads,errors=mock.counts()
    assert not errors and downloads==0
    assert req.count('register')==1 and req.count('raids')==1 and len(pack)==1
    assert pack[0]['stats']['kills']==0 and pack[0]['quality']['app']==[0,6,2]
    assert len(journal_rows())==2
    click(switch);wait(lambda:checkbox(switch)==0,10,'sharing paused')
    assert sharing_state()==0
    seed_row('qa-paused',0)
    time.sleep(35)
    now=mock.counts();assert now[0]==req and now[1]==pack and not now[3]
    assert len(journal_rows())==3
    rights_ui(w,True)
    now=mock.counts();assert now[0]==req and now[1]==pack and not now[3]
    assert len(journal_rows())==3
    # Test the ordinary Settings opt-in, then explicit revoke while ON.
    click(switch);wait(lambda:checkbox(switch)==1,10,'explicit settings grant')
    wait(lambda:mock.counts()[0].count('register')==2,45,'new settings consent registers same key')
    assert sharing_state()==1
    rights_ui(w,True,scope='revoke')
    wait(lambda:checkbox(switch)==0,10,'revoke visible local state')
    assert len(journal_rows())==3 and len(mock.counts()[1])==1
    # Separate erasure request: proof, not data removal or implicit re-opt-in.
    click(switch);wait(lambda:checkbox(switch)==1,10,'fresh explicit grant for erase test')
    wait(lambda:mock.counts()[0].count('register')==3,45,'same existing key re-registration for erase case')
    rights_ui(w,True,scope='erase')
    wait(lambda:checkbox(switch)==0,10,'erase visible local state')
    assert len(journal_rows())==3 and len(mock.counts()[1])==1
    print('PASS explicit Allow sharing grants consent, real MSVC transport over locally trusted HTTPS exports only new synthetic raid (0 kills preserved), old and paused stay local; no raw fields.',flush=True)

try:
    blocked_app_setup()
    if case=='preflight':
        print('PASS disposable TLS/firewall preflight; no app installed or launched.',flush=True)
    else:
        upgrade_case() if upgrade else consent_case(case in {'confirm','capacity'})
        print('PASS disposable case',case,'source',os.environ['APP_REVISION'],'tree',os.environ['APP_TREE'],
              'candidate installer SHA256',candidate_sha,'candidate EXE SHA256',candidate_binary,flush=True)
finally:
    try:stop_apps()
    finally:server.shutdown();server.server_close()
    try:
        if fw_installed:ps("Get-NetFirewallRule -DisplayName '"+fw_name+"' -ErrorAction SilentlyContinue | Remove-NetFirewallRule")
    finally:
        if cert_installed:subprocess.run(['certutil.exe','-delstore','Root',thumb],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=30,check=True)

