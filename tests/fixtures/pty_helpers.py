"""Helpers for subprocesses running on a pseudoterminal."""
import errno
import os
import select
import time


def drain_wait(process, timeout, fd):
    """Keep a final terminal redraw from blocking the child during exit."""
    deadline = time.monotonic() + timeout
    while process.poll() is None:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            break
        try:
            if select.select([fd], [], [], min(0.05, remaining))[0]:
                if not os.read(fd, 65536):
                    break
        except OSError as error:
            if error.errno != errno.EIO:
                raise
            # Some PTYs report EIO instead of EOF when the slave closes.
            break
    return process.wait(timeout=max(0, deadline - time.monotonic()))
