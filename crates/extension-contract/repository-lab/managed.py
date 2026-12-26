"""Private HTTPS extension mirror and operator files in a disposable home."""

from contextlib import ExitStack
from datetime import UTC, datetime, timedelta
from hashlib import sha256
import json
from pathlib import Path
import re
import signal
from socketserver import TCPServer
import ssl
import sys
from tempfile import NamedTemporaryFile, TemporaryDirectory
import time

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

from editions import Publisher, tool_path
from loopback import Mirror
from repository import Repository

HOST = "mirror.example.org"
NAMESPACE = "kiln"


def _tls() -> tuple[ssl.SSLContext, str]:
    """One local CA and a short-lived server certificate. No system trust changes."""
    ca_key = ec.generate_private_key(ec.SECP256R1())
    key = ec.generate_private_key(ec.SECP256R1())
    issuer = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, "Zerus test CA")])
    now = datetime.now(UTC)
    base = (
        x509.CertificateBuilder().issuer_name(issuer)
        .not_valid_before(now - timedelta(minutes=5)).not_valid_after(now + timedelta(hours=2))
    )
    root = (
        base.serial_number(x509.random_serial_number()).subject_name(issuer)
        .public_key(ca_key.public_key())
        .add_extension(x509.BasicConstraints(ca=True, path_length=0), critical=True)
        .sign(ca_key, hashes.SHA256())
    )
    leaf = (
        base.serial_number(x509.random_serial_number()).subject_name(
            x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, HOST)])
        ).public_key(key.public_key())
        .add_extension(x509.SubjectAlternativeName([x509.DNSName(HOST)]), critical=False)
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
        .sign(ca_key, hashes.SHA256())
    )
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    # Python's load_cert_chain needs a path. Unlink the private file before binding.
    with NamedTemporaryFile() as chain:
        chain.write(leaf.public_bytes(serialization.Encoding.PEM))
        chain.write(key.private_bytes(
            serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()
        ))
        chain.flush()
        context.load_cert_chain(chain.name)
    return context, root.public_bytes(serialization.Encoding.DER).hex()


class HttpsMirror(Mirror):
    protocol = "HTTP/1.1"
    origin_host = "https://" + HOST
    paths = re.compile(
        r"/metadata/(?:timestamp|[1-9][0-9]{0,9}\.(?:root|snapshot|targets|kiln))\.json"
        r"|/targets/kiln/[0-9a-f]{64}\.catalog\.json"
    )

    def bind(self, handler):
        context, ca = _tls()

        class Server(TCPServer):
            def get_request(self):
                sock, address = super().get_request()
                sock.settimeout(1)
                try:
                    return context.wrap_socket(sock, server_side=True), address
                except OSError:
                    sock.close()
                    raise

        server = Server(("127.0.0.1", 0), handler)
        ip, port = server.server_address
        self.descriptor = dict(schema=1, host=HOST, ip=ip, port=port, caDer=ca)
        return server


def publish(path: Path, document: dict) -> str:
    data = json.dumps(document, separators=(",", ":")).encode()
    with NamedTemporaryFile(dir=path.parent, delete=False) as pending:
        pending.write(data)
    Path(pending.name).replace(path)
    return sha256(data).hexdigest()


class ManagedLab:
    """Single-machine test operator. Both the client and the mirror are disposable."""

    def __enter__(self):
        with ExitStack() as cleanup:
            self.home = Path(cleanup.enter_context(TemporaryDirectory()))
            self.directory = self.home
            for name in (".config", "hgs", "extension-source"):
                self.directory /= name
                self.directory.mkdir(mode=0o700)
            self._listeners = cleanup.enter_context(ExitStack())
            self._start(40)
            self._online()
            self.cleanup = cleanup.pop_all()
        return self

    def __exit__(self, *exc):
        self.cleanup.close()

    def _online(self):
        self.mirror = self._listeners.enter_context(HttpsMirror(self.files))
        self.online = True
        publish(self.directory / "mirror.json", self.mirror.descriptor)

    def _start(self, edition):
        self.repo, self.publisher = Repository(), Publisher()
        self.issue(edition)
        self.checkpoint()

    def checkpoint(self):
        # The operator's independent endorsement is intentionally static across updates.
        self.trust = dict(
            schema=1, namespace=NAMESPACE, bootstrap=self.repo.bootstrap.hex(),
            publisherKey=self.publisher.key, sequence=self.edition,
            digest=sha256(self.payload).hexdigest(), validUntil=int(time.time()) + 3600,
        )
        self.source = publish(self.directory / "trust.json", self.trust)

    def issue(self, edition, *, expired=False):
        self.edition = edition
        self.payload = self.publisher.issue(tool_path(), edition, namespace=NAMESPACE, expired=expired)
        self.files = self.repo.publish(self.payload, namespace=NAMESPACE)

    def command(self, name):
        if name == "offline" and self.online:
            self._listeners.close()
            self.online = False
            return
        if name == "online" and not self.online:
            self._online()
            return
        if not self.online:
            raise ValueError("Offline")
        if name == "update":
            if self.edition == 40:
                self.repo.rotate_root()
            self.issue(self.edition + 1)
        elif name == "recover":
            self._start(self.edition + 1)
        elif name in ("revoke", "restore"):
            self.files = self.repo.publish(self.payload, namespace=NAMESPACE, revoke=name == "revoke")
        elif name == "cut":
            self.mirror.cut = next(p for p in self.files if p.startswith("/targets/"))
            return
        else:
            raise ValueError("Unknown command")
        self.mirror.cut = None
        self.mirror.files = self.files


def interactive():
    with ManagedLab() as lab:
        def report(status):
            print(json.dumps(dict(
                status=status, home=str(lab.home), source=lab.source, edition=lab.edition,
                requests=len(lab.mirror.requests), online=lab.online,
            )), flush=True)

        report("ready")
        while raw := sys.stdin.buffer.readline(64):
            if len(raw) >= 64:
                raise ValueError("Command too long")
            name = raw.rstrip(b"\r\n").decode("ascii", "replace")
            if name == "quit":
                break
            try:
                lab.command(name)
            except ValueError:
                report("error")
            else:
                report(name)
        report("quit")


if __name__ == "__main__":
    def stop(*_):
        raise KeyboardInterrupt

    for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, stop)
    try:
        interactive()
    except (KeyboardInterrupt, BrokenPipeError):
        pass
