"""Disposable GitHub-hosted Windows only. No package artifacts or user data."""
import ctypes as C
from ctypes import wintypes as W
from datetime import datetime, timedelta, timezone
import hashlib, json, os, re, shutil, socketserver, sqlite3, ssl, subprocess, tempfile, threading, time, winreg
from pathlib import Path

assert os.name == 'nt' and os.environ.get('GITHUB_ACTIONS') == 'true' and os.environ.get('RUNNER_ENVIRONMENT') == 'github-hosted'
assert not any(k in os.environ for k in ('GH_TOKEN','GITHUB_TOKEN','TARKOV_STATS_APP_TOKEN'))
case=os.environ['QA_CASE']
assert case == 'upgrade-standard'
setup_ru=case=='decline-ru'
root=Path(tempfile.mkdtemp(prefix='TarkovStatsSynthetic063-',dir=os.environ['RUNNER_TEMP']))
candidate=Path(os.environ['RUNNER_TEMP'])/'candidate-063'
next_dir=candidate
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
OLD_SHA='fdee851d7053a582ddec24a83576f355db38d7a88fd4e9488e85da29d8c625f0'
OLD_EXE_SHA='11bea70116a2be2e739b8997b580036b7ba266e58a01114ee53ea57a1f3956e1'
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
old=root/'old-062.exe'
if upgrade:
    subprocess.run([str(system_curl),'-q','--silent','--fail','--location','--max-redirs','4','--proto','=https','--proto-redir','=https',
                     '--max-time','90','--max-filesize','6000000','--output',str(old),
                     'https://github.com/Namsr/tarkov-stats-app/releases/download/v0.6.2/TarkovStatsSetup.exe'],check=True,timeout=100)
    assert digest(old)==OLD_SHA
    print('PASS downloaded official 0.6.2 with pinned hash.',flush=True)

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
    code={200:'OK',204:'No Content',400:'Bad Request',401:'Unauthorized',403:'Forbidden',404:'Not Found',409:'Conflict',410:'Gone',422:'Invalid',429:'Too Many Requests',502:'Bad Gateway',503:'Service Unavailable'}[status]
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
                if host=='tarkovstats.ru':
                    # Any attempted contribution is a failure, even against our inert proxy.
                    with mock.lock:mock.app_requests.append('unexpected contribution')
                    response(secure,403);return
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
cert_installed=False;fw_installed=False;fw_name='TarkovStats-Synthetic-QA-Curl';fw_app='TarkovStats-Synthetic-QA-App'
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
    # Explicit ranges cover all non-loopback IPv4 and all IPv6. Verify
    # effective policy, not only creation of a rule in the local policy store.
    scopes="@('0.0.0.0-126.255.255.255','128.0.0.0-255.255.255.255','::/0')"
    ps("$ErrorActionPreference='Stop'; if (@(Get-NetFirewallProfile -PolicyStore ActiveStore | Where-Object Enabled -ne True).Count -ne 0) { throw 'Firewall profile disabled' }; New-NetFirewallRule -DisplayName '"+fw_name+"' -Direction Outbound -Action Block -Program '"+str(system_curl)+"' -RemoteAddress "+scopes+" -Profile Any | Out-Null")
    fw_installed=True
    ps("$ErrorActionPreference='Stop'; New-NetFirewallRule -DisplayName '"+fw_app+"' -Direction Outbound -Action Block -Program '"+str(exe)+"' -RemoteAddress "+scopes+" -Profile Any | Out-Null")
    for rule,program in ((fw_name,system_curl),(fw_app,exe)):
        ps("$ErrorActionPreference='Stop'; $r=Get-NetFirewallRule -PolicyStore ActiveStore -DisplayName '"+rule+"'; if (@($r).Count -ne 1 -or $r.Enabled -ne 'True' -or $r.Action -ne 'Block' -or $r.Direction -ne 'Outbound' -or $r.Profile -ne 'Any') { throw 'Synthetic network block not active' }; if (($r | Get-NetFirewallApplicationFilter).Program -ine '"+str(program)+"') { throw 'Wrong program filter' }; $ra=@(($r | Get-NetFirewallAddressFilter).RemoteAddress); if (@("+scopes+" | Where-Object { $ra -notcontains $_ }).Count -ne 0) { throw 'Wrong non-loopback address filter' }")
    # Negative control is an anonymous GET to public GitHub only: never a
    # request to the production app endpoint. The exact curl must fail direct.
    direct=subprocess.run([str(system_curl),'-q','--silent','--noproxy','*','--proto','=https','--connect-timeout','4','--max-time','7','--output','NUL','https://api.github.com/'],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=12)
    assert direct.returncode!=0,'Direct internet curl not blocked'
    print('PASS effective firewall profiles, exact programs and all non-loopback routes; direct public GET blocked.',flush=True)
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

def journal_snapshot():
    verdict={}
    with sqlite3.connect((data/'journal.db').as_uri()+'?mode=ro',uri=True,timeout=15) as db:
        assert db.execute('pragma integrity_check').fetchone()==('ok',)
        for table in ('raids','raid_combat','raid_screen','raid_metrics','outcomes','import_start'):
            verdict[table]=db.execute('SELECT * FROM '+table+' ORDER BY 1').fetchall()
    return verdict

def upgrade_case():
    subprocess.run([str(old),'/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-','/LANG=english','/DIR='+str(app),'/LOGSPATH='+str(logs),'/MERGETASKS=!watchgame'],check=True,cwd=root,env=env,timeout=140)
    assert reg(UNINST,'DisplayVersion')=='0.6.2' and digest(exe)==OLD_EXE_SHA
    # Deliberately varied test preferences, not any owner's actual settings.
    # An existing borderless preference avoids a new-choice dialog during this upgrade proof.
    set_flags({'RaidOCR':1,'CombatOCR':1,'CombatDetails':0,'BackgroundOCR':0,'Borderless':1,'WatchGame':0,'AutoUpdateChecks':1,'CloseToTray':1,'SaveRaidScreens':0})
    with winreg.OpenKey(HK,KEY,0,winreg.KEY_SET_VALUE) as k:
        winreg.SetValueEx(k,V7,0,winreg.REG_SZ,'off')
    seed_row('qa-old',86400)
    seed_row('qa-old-two',172800)
    print('PASS official 0.6.2 installed with pinned binary; synthetic history and varied preferences prepared.',flush=True)
    w=ensure_app();oldpid=pid(w)
    switch=settings_switch(w);assert checkbox(switch)==0
    assert sharing_state()==0
    names=['LogsPath','RaidOCR','CombatOCR','CombatDetails','BackgroundOCR','Borderless','WatchGame','AutoUpdateChecks','Language','CloseToTray','SaveRaidScreens',V7]
    saved={n:reg(KEY,n) for n in names};rows=journal_rows();before=journal_snapshot();assert len(rows)==2
    home=control(w,107)
    if home:click(home);time.sleep(.4)
    wait(lambda:control(w,180) and 'Install and restart v0.6.3' in label(control(w,180)),55,'verified exact v0.6.3 update arrow')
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
    assert journal_snapshot()==before and sharing_state()==0
    for name,installed in [('PRIVACY.md',app/'PRIVACY.md'),('LICENSE',app/'LICENSE'),('THIRD_PARTY_NOTICES.md',app/'THIRD_PARTY_NOTICES.md'),('Map-Thumbnails-License.md',app/'Map-Thumbnails-License.md'),('Rust-Crates.txt',app/'licenses'/'Rust-Crates.txt'),('COPYRIGHT-library.html',app/'licenses'/'COPYRIGHT-library.html')]:
        assert digest(installed)==digest(candidate/'verified-notices'/name)
    print('PASS all six installed notices are the exact packaged bytes.',flush=True)
    assert digest(marker)==log_hash and set(logs.iterdir())=={marker}
    assert not list((data/'Updates').glob('Setup-*'))
    assert_no_app_requests()
    assert mock.counts()[2]==1
    print('PASS official 0.6.2 -> exact main 0.6.3 via actual HTTPS metadata/digest/verified installer, modal pause and sampled monotonic progress',progress,
          '; distinct process relaunched, two synthetic raids and associated fields, import watermark, and settings preserved; zero contribution requests.',flush=True)


# The following permission fixture runs ONLY in the disposable GitHub runner,
# never in the owner's session. Change test-user consent values and verify the
# actual Windows API response; do not override a system-policy refusal or click
# an OS consent dialog. Nothing from this fixture leaves the disposable VM.
CONSENT=r'SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\graphicsCaptureWithoutBorder'
def permission_value(path,value):
    with winreg.CreateKeyEx(HK,path,0,winreg.KEY_SET_VALUE) as k:
        winreg.SetValueEx(k,'Value',0,winreg.REG_SZ,value)

def reset_app_offer():
    set_flags({'RaidOCR':1,'CombatOCR':1,'BackgroundOCR':1,'WatchGame':1,'Borderless':0,'AutoUpdateChecks':0})
    with winreg.OpenKey(HK,KEY,0,winreg.KEY_SET_VALUE) as k:
        try:winreg.DeleteValue(k,'BorderPromptV1')
        except FileNotFoundError:pass

def permission_window_run(allow):
    stop_apps()
    reset_app_offer()
    worker=subprocess.Popen([str(exe),'--watch-game','--logs',str(logs),'--lang','en'],cwd=app,env=env)
    def own_windows():
        return [h for h in windows() if classname(h)=='TarkovStatsJournalV3' and processpath(pid(h))==exe]
    journal=wait(lambda:next(iter(own_windows()),None),30,'hidden watcher journal')
    assert not u.IsWindowVisible(journal),'watcher opened an unsolicited journal'
    subprocess.Popen([str(exe),'--logs',str(logs),'--lang','en'],cwd=app,env=env)
    wait(lambda:u.IsWindowVisible(journal),20,'activation of existing watcher')
    assert pid(journal)==worker.pid
    def owned_dialog():
        return next((h for h in windows() if pid(h)==worker.pid and classname(h)=='#32770' and u.IsWindowVisible(h)),None)
    dialog=wait(owned_dialog,20,'one-time application border prompt')
    expected='Hide the yellow border when capturing' if allow else 'Windows is blocking borderless capture'
    assert any(expected in label(c) for c in windows(dialog)),'unexpected permission dialog'
    # This is our own application dialog on synthetic data, not a Windows
    # privacy prompt. The genuine system consent, if required, is not clicked.
    button=wait(lambda:control(dialog,6 if allow else 7),5,'app-owned Yes/No')
    click(button)
    wait(lambda:not u.IsWindowVisible(dialog),10,'app dialog closed')
    wait(lambda:reg(KEY,'BorderPromptV1',0)==1,10,'durable choice marker')
    assert reg(KEY,'Borderless')==int(allow)
    subprocess.Popen([str(exe),'--logs',str(logs),'--lang','en'],cwd=app,env=env)
    time.sleep(2)
    assert not owned_dialog(),'repeated activation prompted again'
    assert reg(KEY,'RaidOCR')==1 and reg(KEY,'CombatOCR')==1
    print('PASS actual installed journal, existing hidden watcher activation, application permission flow and no repeated prompt:', 'Allowed' if allow else 'DeniedByUser',flush=True)
    stop_apps()

def yellow_perimeter(h):
    # Sample only the edge of the self-created STATIC fixture window in the
    # disposable desktop. Do not retain or transmit other desktop pixels.
    u.GetWindowRect.argtypes=(W.HWND,C.POINTER(W.RECT))
    u.GetDC.argtypes=(W.HWND,);u.GetDC.restype=W.HDC
    u.ReleaseDC.argtypes=(W.HWND,W.HDC)
    g=C.WinDLL('gdi32',use_last_error=True)
    g.GetPixel.argtypes=(W.HDC,C.c_int,C.c_int);g.GetPixel.restype=W.DWORD
    rect=W.RECT()
    if not u.GetWindowRect(h,C.byref(rect)):return 0
    dc=u.GetDC(None)
    if not dc:return 0
    pts=set()
    for d in range(-8,9):
        for x in range(rect.left+25,rect.right-25,10):
            pts.add((x,rect.top+d));pts.add((x,rect.bottom+d))
        for y in range(rect.top+25,rect.bottom-25,10):
            pts.add((rect.left+d,y));pts.add((rect.right+d,y))
    try:
        n=0
        for x,y in pts:
            v=g.GetPixel(dc,x,y)
            if v==0xffffffff:continue
            r=v&255;gr=(v>>8)&255;b=(v>>16)&255
            if r>180 and gr>150 and b<100 and abs(r-gr)<100:n+=1
        return n
    finally:u.ReleaseDC(None,dc)

def permission_probe(allow):
    diagnostic=candidate/'border_check.exe'
    p=subprocess.Popen([str(diagnostic),'--local-qa' if allow else '--denied-qa'],cwd=root,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    best=0;limit=time.monotonic()+13
    while p.poll() is None and time.monotonic()<limit:
        for h in windows():
            if pid(h)==p.pid and classname(h).lower()=='static' and u.IsWindowVisible(h) and 'Yellow border check' in title(h):
                best=max(best,yellow_perimeter(h))
        time.sleep(.15)
    try:out,err=p.communicate(timeout=2)
    except subprocess.TimeoutExpired:
        p.terminate();p.communicate(timeout=5)
        raise AssertionError('Native permission sample timed out; no OS consent clicked')
    out=out.decode('utf-8','replace')
    expectation='allowed' if allow else 'denied by user'
    assert p.returncode==0
    assert 'Before request — '+expectation in out and 'Windows response — '+expectation in out and 'After request — '+expectation in out, 'Guest did not reproduce the requested Windows permission state'
    assert 'Capture — frame received' in out, 'Guest WGC sample did not receive a frame'
    assert 'Borderless mode — '+('accepted by the API' if allow else 'not requested') in out
    print('PASS isolated WGC frame with',expectation,'; yellow perimeter samples:',best,flush=True)
    return best

def permission_case():
    stop_apps()
    keys=[CONSENT,CONSENT+r'\NonPackaged']
    original={path:reg(path,'Value',None) for path in keys}
    try:
        for path in keys:permission_value(path,'Deny')
        denied=permission_probe(False)
        permission_window_run(False)
        for path in keys:permission_value(path,'Allow')
        allowed=permission_probe(True)
        permission_window_run(True)
        assert denied>=20 and allowed<=max(3,denied//10), 'Visual yellow indicator could not be independently confirmed in the guest compositor'
        assert_no_app_requests()
        print('PASS guest visual perimeter contrast on OFF and ON, normal capture in both states.',flush=True)
    finally:
        stop_apps()
        for path,value in original.items():
            if value is not None:permission_value(path,value)
            else:
                with winreg.OpenKey(HK,path,0,winreg.KEY_SET_VALUE) as k:
                    try:winreg.DeleteValue(k,'Value')
                    except FileNotFoundError:pass

result_path=Path(os.environ['RUNNER_TEMP'])/'app063-permission-result.json'
try:
    blocked_app_setup()
    upgrade_case()
    print('PASS exact main setup and real update path; source',os.environ['APP_REVISION'],'tree',os.environ['APP_TREE'],flush=True)
    try:
        permission_case()
        result={'status':'pass'}
    except Exception as e:
        # Failure is explicitly a publication blocker; artifact remains available
        # for the verified upgrade only. Don't pretend this is a passed UI test.
        print('PERMISSION_GATE_HOLD:',type(e).__name__,str(e),flush=True)
        result={'status':'hold','reason':str(e)}
    result_path.write_text(json.dumps(result),encoding='utf-8')
finally:
    try:stop_apps()
    finally:server.shutdown();server.server_close()
    try:
        if fw_installed:
            for rule in (fw_name,fw_app):
                ps("Get-NetFirewallRule -DisplayName '"+rule+"' -ErrorAction SilentlyContinue | Remove-NetFirewallRule")
    finally:
        if cert_installed:subprocess.run(['certutil.exe','-delstore','Root',thumb],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=30,check=True)
