import time, pytest
from itsdangerous import TimedSerializer, URLSafeTimedSerializer, SignatureExpired, BadSignature

def at(monkeypatch, t):
    monkeypatch.setattr(time, "time", lambda: t)

@pytest.mark.parametrize("cls", [TimedSerializer, URLSafeTimedSerializer])
def test_refresh_resets_age(monkeypatch, cls):
    s = cls("k")
    at(monkeypatch, 1000)
    tok = s.dumps({"a": [1, 2]})
    at(monkeypatch, 1050)
    new = s.refresh(tok, max_age=100)
    assert type(new) is type(tok)
    at(monkeypatch, 1140)  # original would be 140 old, refreshed is 90 old
    assert s.loads(new, max_age=100) == {"a": [1, 2]}
    with pytest.raises(SignatureExpired):
        s.loads(tok, max_age=100)

def test_refresh_expired_raises(monkeypatch):
    s = TimedSerializer("k")
    at(monkeypatch, 1000); tok = s.dumps(1)
    at(monkeypatch, 1500)
    with pytest.raises(SignatureExpired):
        s.refresh(tok, max_age=100)
    # no max_age means no expiry check
    assert s.loads(s.refresh(tok)) == 1

def test_refresh_bad_signature():
    s = TimedSerializer("k")
    tok = s.dumps(1)
    with pytest.raises(BadSignature):
        s.refresh(tok[:-2] + "xx")
    with pytest.raises(BadSignature):
        TimedSerializer("other").refresh(tok)

def test_refresh_rotates_key(monkeypatch):
    old = TimedSerializer("old")
    at(monkeypatch, 1000); tok = old.dumps("hi")
    rot = TimedSerializer(["old", "new"])
    assert rot.loads(tok) == "hi"
    new = rot.refresh(tok)
    assert TimedSerializer("new").loads(new) == "hi"
    with pytest.raises(BadSignature):
        old.loads(new)

def test_refresh_url_safe_compressed_roundtrip(monkeypatch):
    s = URLSafeTimedSerializer("k")
    payload = {"x": "a" * 5000}
    at(monkeypatch, 1000); tok = s.dumps(payload)
    assert tok.startswith(".")  # compressed
    new = s.refresh(tok)
    assert new.startswith(".")
    assert s.loads(new) == payload

def test_refresh_bytes_in_bytes_out():
    s = TimedSerializer("k")
    tok = s.dumps(5).encode()
    new = s.refresh(tok)
    assert isinstance(new, bytes) and s.loads(new) == 5

def test_refresh_respects_salt():
    a = TimedSerializer("k", salt="a"); b = TimedSerializer("k", salt="b")
    with pytest.raises(BadSignature):
        b.refresh(a.dumps(1))
