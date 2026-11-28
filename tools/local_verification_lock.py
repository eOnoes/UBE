"""Keep build and native verification wrappers from replacing executables in use."""
from contextlib import contextmanager
from pathlib import Path
import os

@contextmanager
def verification_lock():
    path=Path(__file__).resolve().parent.parent/'artifacts/runtime/local-verification.lock'
    path.parent.mkdir(parents=True,exist_ok=True)
    with path.open('a+b') as handle:
        if handle.seek(0,os.SEEK_END)==0:
            handle.write(b'0');handle.flush()
        handle.seek(0)
        try:
            if os.name=='nt':
                import msvcrt
                msvcrt.locking(handle.fileno(),msvcrt.LK_NBLCK,1)
            else:
                import fcntl
                fcntl.flock(handle.fileno(),fcntl.LOCK_EX|fcntl.LOCK_NB)
        except OSError as error:
            raise SystemExit('Another local build/native verification is active; wait for its owned session to finish.') from error
        try:yield
        finally:
            handle.seek(0)
            if os.name=='nt':msvcrt.locking(handle.fileno(),msvcrt.LK_UNLCK,1)
            else:fcntl.flock(handle.fileno(),fcntl.LOCK_UN)
