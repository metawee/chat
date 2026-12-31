"""A whole update of the built program: update_test.py <setup.exe or .app>. Only for a build machine:
it installs the program, replaces its settings and trusts a certificate made for the test.

The installed copy is pointed at the test's own update page and key by replacing bytes of the same length;
the program itself has no switch for that. It is offered updates it must refuse, then the real package."""
import hashlib, http.server, json, os, pathlib, shutil, ssl, subprocess, sys, tempfile, threading, time

if not os.environ.get("CI"):
    sys.exit("only on a build machine")
HERE = pathlib.Path(__file__).parent
PACKAGE = pathlib.Path(sys.argv[1]).resolve()
WINDOWS = os.name == "nt"
ID = "com.shawkygroup.whatsapp"
config = json.loads((HERE.parents[1] / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))["plugins"]["updater"]
work = pathlib.Path(tempfile.mkdtemp())
site = work / "site"
site.mkdir()
requests = []


def run(*args, **more):
    done = subprocess.run([str(a) for a in args], capture_output=True, text=True, **more)
    if done.returncode: sys.exit(f"{args[0]} failed ({done.returncode}): {done.stderr.strip()[-600:]}")
    return done.stdout.strip()


def feed(keys, *more): return run("node", HERE / "feed.mjs", work / keys, *more)
def sha(path): return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def certificate():
    def make(name, text):
        (work / name).write_text(text)
        return work / name
    openssl = shutil.which("openssl")
    ca = make("ca.cnf", "[req]\ndistinguished_name=dn\nprompt=no\nx509_extensions=v3\n[dn]\nCN=CWS update test\n[v3]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\nsubjectKeyIdentifier=hash\n")
    leaf = make("leaf.cnf", "[req]\ndistinguished_name=dn\nprompt=no\n[dn]\nCN=127.0.0.1\n")
    ext = make("leaf.ext", "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\nauthorityKeyIdentifier=keyid\n")
    new = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"]
    run(openssl, "req", "-x509", *new, "-days", "30", "-config", ca, "-keyout", work / "ca.key", "-out", work / "ca.pem")
    run(openssl, "req", "-new", *new, "-config", leaf, "-keyout", work / "leaf.key", "-out", work / "leaf.csr")
    run(openssl, "x509", "-req", "-in", work / "leaf.csr", "-CA", work / "ca.pem", "-CAkey", work / "ca.key", "-CAcreateserial",
        "-days", "30", "-sha256", "-extfile", ext, "-out", work / "leaf.pem")
    if WINDOWS:
        run("certutil", "-addstore", "Root", work / "ca.pem")
    else:
        # Without this macOS asks for a password in a window. Newer versions refuse it, and may not need it.
        allowed = subprocess.run(["sudo", "security", "authorizationdb", "write", "com.apple.trust-settings.admin", "allow"], capture_output=True, text=True)
        if allowed.returncode: print("note: authorizationdb:", allowed.stderr.strip()[-300:])
        run("sudo", "security", "add-trusted-cert", "-d", "-r", "trustRoot", "-k", "/Library/Keychains/System.keychain", work / "ca.pem", timeout=60)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(work / "leaf.pem", work / "leaf.key")
    return context


class Site(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a, **k): super().__init__(*a, directory=str(site), **k)
    def log_message(self, *a): pass
    def do_GET(self):
        requests.append(self.path.split("?")[0])
        if self.path.startswith("/moved/"):  # GitHub sends every download to another address
            self.send_response(302)
            self.send_header("Location", self.path[6:])
            self.end_headers()
        else:
            super().do_GET()


def pids():
    if WINDOWS:
        out = run("powershell", "-NoProfile", "-Command", "Get-Process cws-whatsapp -ErrorAction SilentlyContinue | ForEach-Object Id; exit 0")
    else:
        out = subprocess.run(["pgrep", "-x", "cws-whatsapp"], capture_output=True, text=True).stdout
    return [int(line) for line in out.split()]


def stop():
    if WINDOWS: subprocess.run(["taskkill", "/F", "/IM", "cws-whatsapp.exe"], capture_output=True)
    else: subprocess.run(["pkill", "-x", "cws-whatsapp"])
    until("closed", lambda: not pids(), quiet=True)


def until(what, true, seconds=60, quiet=False):
    end = time.time() + seconds
    while time.time() < end:
        if true():
            if not quiet: print("ok  ", what, flush=True)
            return
        time.sleep(0.4)
    print("requests:", requests)
    if (work / "app.log").exists(): print((work / "app.log").read_text(errors="replace")[-3000:])
    sys.exit("FAIL " + what)


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
server.socket = certificate().wrap_socket(server.socket, server_side=True)
threading.Thread(target=server.serve_forever, daemon=True).start()
address = f"https://127.0.0.1:{server.server_port}"

if WINDOWS:
    run(PACKAGE, "/S")
    exe = next(pathlib.Path(os.environ["LOCALAPPDATA"]).rglob("cws-whatsapp.exe"))
    data = pathlib.Path(os.environ["APPDATA"]) / ID
    package = shutil.copy(PACKAGE, site / "package")
else:
    app = pathlib.Path("/Applications") / PACKAGE.name
    run("ditto", PACKAGE, app)
    exe = app / "Contents/MacOS/cws-whatsapp"
    data = pathlib.Path.home() / "Library/Application Support" / ID
    package = site / "package"
    run("tar", "-czf", package, "-C", PACKAGE.parent, PACKAGE.name, env={**os.environ, "COPYFILE_DISABLE": "1"})
real = sha(exe)

endpoint, own = config["endpoints"][0], address + "/whatsapp.json?"
content = exe.read_bytes()
for old, new in ((endpoint, own + "x" * (len(endpoint) - len(own))), (config["pubkey"], feed("keys"))):
    if len(old) != len(new) or old.encode() not in content: sys.exit("cannot replace " + old[:40])
    content = content.replace(old.encode(), new.encode())
exe.write_bytes(content)
if not WINDOWS: run("codesign", "--force", "--sign", "-", app)
changed = sha(exe)
data.mkdir(parents=True, exist_ok=True)
saved = {"url": "https://example.com/", "scheme": "cwsupdatetest", "updateWithoutAsking": True}
(data / "settings.json").write_text(json.dumps(saved))


def start():
    requests.clear()
    with open(work / "app.log", "w") as log: subprocess.Popen([str(exe)], stdout=log, stderr=log)


def refuse(what, downloads):
    start()
    until("asks for the update page", lambda: "/whatsapp.json" in requests)
    if downloads: until("downloads it", lambda: "/package" in requests)
    time.sleep(5)
    if sha(exe) != changed or not pids() or (not downloads and "/package" in requests): sys.exit("FAIL " + what)
    print("ok   refused:", what, flush=True)
    stop()


def offer(version, keys="keys", signed=None, described=package):
    feed(keys, version, signed or version, address + "/moved/package", described, site / "whatsapp.json")


feed("other")
offer("0.9.0")
refuse("an older version", False)
offer("9.0.0", keys="other")
refuse("an update signed with another key", True)
offer("9.0.0", signed="1.0.0")
refuse("an old package offered as a new one", True)
(work / "changed").write_bytes(pathlib.Path(package).read_bytes() + b"x")
offer("9.0.0", described=work / "changed")
refuse("a file that is not the signed one", True)

offer("9.0.0")
start()
until("starts", pids)
before = pids()
until("the real package is in place", lambda: exe.exists() and sha(exe) == real, 90)
until("and starts by itself", lambda: len(pids()) == 1 and pids() != before)
if not WINDOWS: run("codesign", "--verify", "--deep", "--strict", app)
time.sleep(3)
if json.loads((data / "settings.json").read_text()) != saved: sys.exit("FAIL the settings stayed")
print("ok   the settings stayed")
stop()
shutil.rmtree(work, ignore_errors=True)
print("all passed")
