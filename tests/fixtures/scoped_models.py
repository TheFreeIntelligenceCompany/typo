"""Edit, reorder, persist and cycle model scopes through the terminal."""
from pty_helpers import drain_wait

import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import time

with tempfile.TemporaryDirectory() as folder:
    root=Path(folder)
    env={"HOME":folder, "PI_CODING_AGENT_DIR":folder,"PATH":"/usr/bin:/bin"}
    models={"baseUrl":"http://fixture.invalid","apiKey":"fixture","models":[{"id":i,"name":i.upper()} for i in ("alpha","beta","gamma")]}
    (root/"models.json").write_text(json.dumps({"providers":{"p":models,"q":{**models,"models":[{"id":"other","name":"Other"}]}}}))
    settings=root/"settings.json"
    settings.write_text(json.dumps({"defaultProvider":"p","defaultModel":"alpha","custom":True}))
    args=[sys.argv[1],"--no-session","--tui-mode","regular"]
    for phase in ("session", "persisted", "unavailable"):
        if phase == "unavailable":
            saved=json.loads(settings.read_text())
            saved["enabledModels"]=["gone/original"]
            settings.write_text(json.dumps(saved))
            (root/"keybindings.json").write_text(json.dumps({"app.models.save":"ctrl+z"}))
        master,slave=pty.openpty()
        proc=subprocess.Popen(args,cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave)
        os.close(slave)
        buf=bytearray()
        def expect(marker,timeout=30):
            limit=time.monotonic()+timeout
            while marker not in buf:
                assert select.select([master],[],[],max(0,limit-time.monotonic()))[0],(marker,buf[-450:])
                buf.extend(os.read(master,32768))
            del buf[:buf.index(marker)+len(marker)]
        def key(keys):
            os.write(master,keys)
        def command(s):
            key(s.encode()+b"\r")
        def scope():
            command("/scoped-models")
            expect(b"Favourite models")
        def close():
            key(b"\x1b")
            expect(b"\x1b[7m \x1b[0m")
        try:
            expect(b"\x1b[7m \x1b[0m",60)
            if phase == "session":
                scope()
                key(b"\x18") # Clear all
                expect(b"Unsaved changes")
                key(b"alpha\r")
                expect("✓ alpha [p]".encode())
                key(b"\x03beta\r") # Ctrl+C clears search
                expect("✓ beta [p]".encode())
                close() # Esc discards: Ctrl+P still walks every model
                assert "enabledModels" not in json.loads(settings.read_text())
                key(b"\x10")
                expect(b"Switched to BETA")
                command("/favorites")
                expect(b"Favourite models")
                expect(b"0 chosen")
                key(b"alpha\r\x03beta\r\x03")
                expect("✓ beta [p]".encode())
                key(b"\x1b[B\x1b[1;3A") # Reorder beta before alpha
                expect(b"Unsaved changes")
                key(b"\x13")
                expect(b"Favourites saved.")
                assert json.loads(settings.read_text())["enabledModels"]==["p/beta","p/alpha"]
                close()
                key(b"\x10")
                expect(b"Switched to ALPHA")
            elif phase == "persisted":
                key(b"\x10")
                expect(b"Switched to BETA")
                scope()
                key(b"other\x10") # Toggle all models of provider q
                expect("✓ other [q]".encode())
                key(b"\x13")
                expect(b"Favourites saved.")
                assert json.loads(settings.read_text())["enabledModels"]==["p/beta","p/alpha","q/other"]
                key(b"\x03\x01\x13") # Enable all and save resets enabledModels
                expect(b"Favourites saved.")
                close()
                assert "enabledModels" not in json.loads(settings.read_text())
                assert json.loads(settings.read_text())["custom"] is True
            else:
                scope()
                expect(b"gone/original [unavailable]")
                key(b"original\r")
                expect(b"No models match.")
                key(b"\x1a")
                expect(b"Favourites saved.")
                close()
                assert json.loads(settings.read_text())["enabledModels"] == []
            command("/quit")
            assert drain_wait(proc, 10, master) == 0
        finally:
            if proc.poll() is None:proc.kill();proc.wait()
            os.close(master)

    # Reordering while a search hides the neighbour keeps the cursor on the moved model.
    kappa={**models,"models":[{"id":i,"name":i.upper()} for i in ("kappa-one","zed","kappa-two")]}
    (root/"models.json").write_text(json.dumps({"providers":{"r":kappa}}))
    (root/"keybindings.json").unlink()
    settings.write_text(json.dumps({"defaultProvider":"r","defaultModel":"zed",
        "enabledModels":["r/kappa-one","r/zed","r/kappa-two"]}))
    master,slave=pty.openpty()
    proc=subprocess.Popen(args,cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave)
    os.close(slave)
    buf=bytearray()
    try:
        expect(b"\x1b[7m \x1b[0m",60)
        command("/scoped-models")
        expect(b"Favourite models")
        key(b"kappa")
        expect("→ ✓ kappa-one [r]".encode())
        key(b"\x1b[B")
        expect("→ ✓ kappa-two [r]".encode())
        key(b"\x1b[1;3A") # Past the hidden zed
        expect(b"Unsaved changes")
        key(b"\r\x13") # Toggle the row under the cursor and save
        expect(b"Favourites saved.")
        assert json.loads(settings.read_text())["enabledModels"]==["r/kappa-one","r/zed"],settings.read_text()
        close()
        command("/quit")
        assert drain_wait(proc, 10, master) == 0
    finally:
        if proc.poll() is None:proc.kill();proc.wait()
        os.close(master)
