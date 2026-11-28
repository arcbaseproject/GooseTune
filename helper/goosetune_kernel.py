"""Fixed sysctl tuning operations shared by the helper and fixture tests."""
import os
from pathlib import Path
import re
import tempfile

KEYS = {
    "vm.swappiness": (0, 200, "Swap I/O cost relative to filesystem paging"),
    "vm.vfs_cache_pressure": (0, 100, "Reclaim preference for filesystem metadata"),
}

def validate(key, text):
    if key not in KEYS or not isinstance(text, str) or not re.fullmatch(r"0|[1-9][0-9]{0,2}", text):
        raise ValueError("Unsupported kernel parameter or value")
    low, high, _ = KEYS[key]
    if not low <= int(text) <= high:
        raise ValueError("Kernel parameter outside supported range")

def owned(path, key):
    if path.is_symlink():
        raise ValueError("Refusing a symbolic link")
    if not path.exists():
        return None
    text = path.read_text()
    prefix = f"# Managed by GooseTune\n{key} = "
    if not text.startswith(prefix) or not text.endswith("\n"):
        raise ValueError("Unrelated sysctl configuration at managed path")
    value = text[len(prefix):-1]
    validate(key, value)
    return value

def persist(path, key, value):
    if value is None:
        path.unlink(missing_ok=True)
    else:
        with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, delete=False) as f:
            f.write(f"# Managed by GooseTune\n{key} = {value}\n")
            f.flush()
            os.fsync(f.fileno())
        os.replace(f.name, path)
    fd = os.open(path.parent, os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)

def paths(entry, proc, conf):
    key = entry["key"]
    validate(key, entry["target"])
    return proc.joinpath(*key.split(".")), conf / ("90-goosetune-" + key + ".conf")

def restore(entry, proc, conf, write):
    live, path = paths(entry, proc, conf)
    current = live.read_text().strip()
    if current not in (entry["before"], entry["target"]):
        raise ValueError("Kernel value changed outside GooseTune")
    if entry["persistent"]:
        existing = owned(path, entry["key"])
        if existing not in (entry["old_config"], entry["target"]):
            raise ValueError("Configuration changed outside GooseTune")
        if existing != entry["old_config"]:
            persist(path, entry["key"], entry["old_config"])
    if current != entry["before"]:
        write(live, entry["before"])

def apply(key, value, persistent, proc, conf, journal, commit, write):
    validate(key, value)
    entry = dict(key=key, target=value, persistent=persistent, status="pending")
    live, path = paths(entry, proc, conf)
    entry["before"] = live.read_text().strip()
    validate(key, entry["before"])
    entry["old_config"] = owned(path, key) if persistent else None
    journal.append(entry)
    commit()
    try:
        if persistent:
            persist(path, key, value)
        write(live, value)
    except Exception:
        restore(entry, proc, conf, write)
        entry["status"] = "rolled back"
        commit()
        raise
    entry["status"] = "applied"
    commit()
