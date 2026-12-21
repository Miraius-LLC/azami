import os
import pathlib
import pty
import select
import signal
import sys
import termios
import time


def until(read):
    deadline = time.monotonic() + 6
    while time.monotonic() < deadline:
        result = read()
        if result:
            return result
        time.sleep(0.01)
    raise AssertionError("timed out waiting for the foreground job")


def supervise(binary, directory):
    signal.signal(signal.SIGTTOU, signal.SIG_IGN)
    shell = os.getpgrp()
    def tty_mode():
        mode = termios.tcgetattr(0)
        # Darwin can mark input for reprocessing after restoring canonical mode.
        mode[3] &= ~getattr(termios, "PENDIN", 0)
        return mode

    original = tty_mode()
    azami = os.fork()
    if azami == 0:
        os.setpgid(0, 0)
        signal.signal(signal.SIGTTOU, signal.SIG_DFL)
        os.kill(os.getpid(), signal.SIGSTOP)
        os.execv(binary, [binary, "agent", "run", "codex", "--", "fixture"])

    job = None
    finished = False

    def wait_child(flags):
        nonlocal finished
        def wait():
            result = os.waitpid(azami, flags | os.WNOHANG)
            return result if result[0] else None

        _, status = until(wait)
        finished = os.WIFEXITED(status) or os.WIFSIGNALED(status)
        return status

    try:
        assert os.WIFSTOPPED(wait_child(os.WUNTRACED))
        os.tcsetpgrp(0, azami)
        os.kill(azami, signal.SIGCONT)
        ready = directory / "ready"
        until(ready.exists)
        job = os.tcgetpgrp(0)
        assert job != shell and job != azami
        os.killpg(job, signal.SIGSTOP)
        assert os.WIFSTOPPED(wait_child(os.WUNTRACED))
        assert os.tcgetpgrp(0) == azami
        assert tty_mode() == original, (tty_mode(), original)

        # Behave like a shell resuming a background job, then bringing it
        # to the foreground. A background resume must leave the shell's TTY.
        os.tcsetpgrp(0, shell)
        os.kill(azami, signal.SIGCONT)
        assert os.WIFSTOPPED(wait_child(os.WUNTRACED))
        assert os.tcgetpgrp(0) == shell
        os.tcsetpgrp(0, azami)
        os.kill(azami, signal.SIGCONT)
        until((directory / "resumed").exists)
        assert os.waitstatus_to_exitcode(wait_child(0)) == 0
        assert tty_mode() == original, (tty_mode(), original)
    finally:
        if not finished:
            if job is not None:
                try:
                    os.killpg(job, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            os.tcsetpgrp(0, azami)
            os.kill(azami, signal.SIGCONT)
            os.waitpid(azami, 0)


binary, scratch = sys.argv[1:]
directory = pathlib.Path(scratch)
fake = directory / "codex"
fake.write_text(
    "#!" + sys.executable + "\n"
    """import os, pathlib, signal, socket, sys, termios, tty
if sys.argv[1] == 'app-server':
    server = socket.socket(socket.AF_UNIX)
    server.bind(sys.argv[3].removeprefix('unix://'))
    server.listen()
    while True:
        signal.pause()

def resume(*_):
    assert os.tcgetpgrp(0) == os.getpgrp()
    assert not termios.tcgetattr(0)[3] & termios.ICANON
    pathlib.Path('resumed').touch()
    raise SystemExit(0)

signal.signal(signal.SIGCONT, resume)
tty.setraw(0)
pathlib.Path('ready').touch()
while True:
    signal.pause()
"""
)
fake.chmod(0o700)
os.environ["PATH"] = str(directory)
pid, master = pty.fork()
if pid == 0:
    supervise(binary, directory)
else:
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        ready, _, _ = select.select([master], [], [], 0.1)
        if ready:
            try:
                data = os.read(master, 65536)
            except OSError:
                data = b""
            if data:
                sys.stdout.buffer.write(data)
        waited, status = os.waitpid(pid, os.WNOHANG)
        if waited:
            os.close(master)
            raise SystemExit(os.waitstatus_to_exitcode(status))
    os.close(master)
    raise AssertionError("the terminal supervisor did not exit")
