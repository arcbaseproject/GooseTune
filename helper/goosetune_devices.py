"""Capability-checked, single-attribute Linux tuning operations."""
from pathlib import Path
import re
import os

def permitted(base, kind, device):
    if kind == "epp" and re.fullmatch(r"policy[0-9]+", device):
        folder = base / "sys/devices/system/cpu/cpufreq" / device
        return folder / "energy_performance_preference", folder / "energy_performance_available_preferences", False
    if kind == "scheduler" and re.fullmatch(r"[a-zA-Z0-9_-]{1,32}", device):
        path = base / "sys/block" / device / "queue/scheduler"
        return path, path, True
    if device == "system":
        if kind == "thp":
            path = base / "sys/kernel/mm/transparent_hugepage/enabled"
            return path, path, True
        if kind == "congestion":
            folder = base / "proc/sys/net/ipv4"
            return folder / "tcp_congestion_control", folder / "tcp_available_congestion_control", False
    raise ValueError("Unsupported device setting")

def inspect(base, kind, device):
    path, options, bracketed = permitted(base, kind, device)
    raw = options.read_text().split()
    if bracketed:
        values = [s[1:-1] for s in raw if s.startswith("[") and s.endswith("]")]
        if len(values) != 1:
            raise ValueError("No unique current value")
        current = values[0]
    else:
        current = path.read_text().strip()
    return path, current, [s.strip("[]") for s in raw]

def set_value(base, kind, device, expected, target):
    path, current, available = inspect(base, kind, device)
    if current == target:
        return
    if current != expected or not re.fullmatch(r"[A-Za-z0-9_-]{1,64}", target) or target not in available:
        raise ValueError("Device changed externally or requested value is unavailable")
    with open(path, "w", opener=lambda p, f: os.open(p, f | os.O_NOFOLLOW)) as stream:
        stream.write(target)
    if inspect(base, kind, device)[1] != target:
        raise ValueError("Device rejected the requested value")

def apply(base, args, rows, commit, boot):
    kind, device, target = args
    _, old, available = inspect(base, kind, device)
    if old == target or old not in available or target not in available:
        raise ValueError("No supported reversible change")
    entry = dict(kind=kind, device=device, before=old, target=target, status="pending", boot=boot)
    rows.append(entry)
    commit()
    try:
        set_value(base, kind, device, old, target)
    except Exception:
        set_value(base, kind, device, target, old)
        entry["status"] = "rolled back"
        commit()
        raise
    entry["status"] = "applied"
    commit()
