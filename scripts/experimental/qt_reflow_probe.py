"""Opt-in Qt runtime diagnostics. Injects Frida into a verified KakaoTalk process.

Diagnostic output is structural only. Not part of the non-injecting blocker.
"""

import argparse
import ctypes
import hashlib
import json
import sys
import threading
import time
from pathlib import Path

FROZEN = bool(getattr(sys, "frozen", False))
ROOT = (
    Path(sys.executable).resolve().parent
    if FROZEN
    else Path(__file__).resolve().parents[2]
)
ASSET_DIR = Path(sys._MEIPASS) / "qt-reflow" if FROZEN else Path(__file__).parent
if not FROZEN:
    sys.path.insert(0, str(ROOT / "target/reflow-probe-deps"))
PROFILE = json.loads((ASSET_DIR / "reflow-profile.json").read_text(encoding="utf-8"))
CONTROL_DIR = ROOT / "evidence/private"
SESSION_ID = ""
STATE_LOCK = threading.Lock()


def stop_file():
    return CONTROL_DIR / "qt-reflow.stop"


def write_state(status, **details):
    import os

    CONTROL_DIR.mkdir(parents=True, exist_ok=True)
    state = CONTROL_DIR / "qt-reflow-state.json"
    tmp = CONTROL_DIR / "qt-reflow-state.tmp"
    with STATE_LOCK:
        tmp.write_text(
            json.dumps(
                {
                    "status": status,
                    "host_pid": os.getpid(),
                    "session_id": SESSION_ID,
                    **details,
                },
                indent=2,
            ),
            encoding="utf-8",
        )
        tmp.replace(state)


def verified_image(pid):
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.argtypes = [ctypes.c_uint32, ctypes.c_int, ctypes.c_uint32]
    kernel.OpenProcess.restype = ctypes.c_void_p
    kernel.QueryFullProcessImageNameW.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint32,
        ctypes.c_wchar_p,
        ctypes.POINTER(ctypes.c_uint32),
    ]
    kernel.CloseHandle.argtypes = [ctypes.c_void_p]
    handle = kernel.OpenProcess(0x1000, False, pid)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        size = ctypes.c_uint32(32768)
        path = ctypes.create_unicode_buffer(size.value)
        if not kernel.QueryFullProcessImageNameW(handle, 0, path, ctypes.byref(size)):
            raise ctypes.WinError(ctypes.get_last_error())
        image = Path(path.value)
        if image.name.lower() != "kakaotalkui.exe":
            raise RuntimeError("Unexpected executable name")
        expected = PROFILE["sha256"].lower()
        if hashlib.sha256(image.read_bytes()).hexdigest() != expected:
            raise RuntimeError("Unverified executable hash")
        for name, digest in PROFILE["qt_dll_sha256"].items():
            if (
                hashlib.sha256((image.parent / name).read_bytes()).hexdigest()
                != digest.lower()
            ):
                raise RuntimeError("Unverified Qt DLL: " + name)
        return image
    finally:
        kernel.CloseHandle(handle)


def discover_main_window(pid):
    user = ctypes.WinDLL("user32", use_last_error=True)
    callback_type = ctypes.WINFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_ssize_t)
    user.EnumWindows.argtypes = [callback_type, ctypes.c_ssize_t]
    user.GetWindowThreadProcessId.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(ctypes.c_uint32),
    ]
    user.GetWindow.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
    user.GetWindow.restype = ctypes.c_void_p
    user.GetWindowTextW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_int]
    user.GetClassNameW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_int]
    matches = []

    def visit(hwnd, _):
        window_pid = ctypes.c_uint32()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(window_pid))
        if window_pid.value != pid or user.GetWindow(hwnd, 4):
            return 1
        title = ctypes.create_unicode_buffer(512)
        class_name = ctypes.create_unicode_buffer(256)
        user.GetWindowTextW(hwnd, title, len(title))
        user.GetClassNameW(hwnd, class_name, len(class_name))
        if (
            title.value == "카카오톡"
            and class_name.value.startswith("Qt6")
            and class_name.value.endswith("QWindowIcon")
        ):
            matches.append(hwnd)
        return 1

    callback = callback_type(visit)
    if not user.EnumWindows(callback, 0):
        raise ctypes.WinError(ctypes.get_last_error())
    if len(matches) != 1:
        raise RuntimeError("Expected one verified main window")
    return matches[0]


def main():
    global CONTROL_DIR, SESSION_ID
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", type=int)
    parser.add_argument("--hwnd", type=int)
    parser.add_argument(
        "--apply",
        action="store_true",
        help="Change verified banner Loader visibility; restore before detach",
    )
    parser.add_argument(
        "--hold",
        action="store_true",
        help="Hold applied experiment until Ctrl+C, then restore",
    )
    parser.add_argument(
        "--stop",
        action="store_true",
        help="Request a held experiment to restore and detach",
    )
    parser.add_argument(
        "--test-enforcement",
        action="store_true",
        help="Simulate one banner show write and verify it is clamped (requires --apply)",
    )
    parser.add_argument(
        "--test-gates",
        action="store_true",
        help="Test structure fences with mutated diagnostic snapshots; no Qt property writes",
    )
    parser.add_argument(
        "--control-dir",
        type=Path,
        help="Private state/control directory used by the native launcher",
    )
    parser.add_argument(
        "--session-id", default="", help="Native launcher ownership token"
    )
    parser.add_argument(
        "--parent-pid",
        type=int,
        default=0,
        help="Restore and detach when the native launcher exits",
    )
    parser.add_argument(
        "--protocol-version",
        action="store_true",
        help="Print native launcher protocol without attaching",
    )
    args = parser.parse_args()
    if args.protocol_version:
        print("qt6-reflow/1", flush=True)
        return
    if args.control_dir:
        CONTROL_DIR = args.control_dir.resolve()
    SESSION_ID = args.session_id
    if args.stop:
        CONTROL_DIR.mkdir(parents=True, exist_ok=True)
        stop_file().write_text("restore-and-detach", encoding="utf-8")
        print("Requested runtime reflow restore and detach.", flush=True)
        return
    if args.hold and not args.apply:
        parser.error("--hold requires --apply")
    if args.test_enforcement and not args.apply:
        parser.error("--test-enforcement requires --apply")
    import frida

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.argtypes = [ctypes.c_uint32, ctypes.c_int, ctypes.c_uint32]
    kernel.OpenProcess.restype = ctypes.c_void_p
    kernel.WaitForSingleObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
    kernel.CloseHandle.argtypes = [ctypes.c_void_p]
    parent_handle = (
        kernel.OpenProcess(0x100000, False, args.parent_pid)
        if args.parent_pid
        else None
    )
    if args.parent_pid and not parent_handle:
        raise RuntimeError("Native launcher is no longer running")
    if args.pid is None:
        matches = [
            p.pid
            for p in frida.get_local_device().enumerate_processes()
            if p.name.lower() == "kakaotalkui.exe"
        ]
        if len(matches) != 1:
            raise RuntimeError("Expected one running KakaoTalkUI.exe")
        args.pid = matches[0]
    image = verified_image(args.pid)
    if args.hwnd is None:
        args.hwnd = discover_main_window(args.pid)
    lock = None
    if args.apply:
        import msvcrt

        lock_path = CONTROL_DIR / "qt-reflow-runtime.lock"
        lock_path.parent.mkdir(parents=True, exist_ok=True)
        lock = lock_path.open("a+b")
        if lock.tell() == 0:
            lock.write(b"0")
            lock.flush()
        lock.seek(0)
        try:
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError as exc:
            lock.close()
            raise RuntimeError("A runtime reflow experiment is already active") from exc
        stop_file().unlink(missing_ok=True)
    agent_path = ASSET_DIR / "qt_reflow_agent.js"
    source = agent_path.read_text(encoding="utf-8").replace(
        "__CONFIG__",
        json.dumps({"hwnd": str(args.hwnd), "imageDirectory": str(image.parent)}),
        1,
    )
    session = frida.attach(args.pid)
    detached = threading.Event()
    session.on("detached", lambda *unused: detached.set())
    script = None
    try:
        script = session.create_script(source)

        def on_message(message, data):
            print(json.dumps(message), flush=True)
            if args.apply and message.get("type") == "send":
                event = message.get("payload", {}).get("event")
                if event in ("owned-loader-destroyed", "maintenance-error"):
                    write_state("REIDENTIFY_REQUIRED", target_pid=args.pid)

        script.on("message", on_message)
        script.load()
        report = script.exports_sync.inspect()
        output = CONTROL_DIR / "qt-reflow-inspect.json"
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(json.dumps(report, indent=2), encoding="utf-8")
        print(
            json.dumps(
                {
                    key: report[key]
                    for key in ["pid", "node_count", "incomplete", "relevant"]
                },
                indent=2,
            ),
            flush=True,
        )
        if args.test_gates:
            gates = script.exports_sync.test_gates()
            (output.parent / "qt-reflow-gates.json").write_text(
                json.dumps(gates, indent=2), encoding="utf-8"
            )
            print(json.dumps(gates, indent=2), flush=True)
        if args.apply:
            script.exports_sync.apply()
            time.sleep(1)
            after = script.exports_sync.inspect()
            result = {
                "before": report["relevant"],
                "after": after["relevant"],
                "status": "APPLIED_EXPERIMENT",
            }

            def by_id(observation):
                return {node["qml_id"]: node for node in observation["relevant"]}

            previous, current = by_id(report), by_id(after)
            main_before, main_after = (
                previous["mainWindowContent"],
                current["mainWindowContent"],
            )
            if (
                (main_before["width"], main_before["height"])
                != (main_after["width"], main_after["height"])
                or current["bannerLoader"]["visible"]
                or abs(current["content"]["height"] - main_after["height"]) > 1
                or current["content"]["height"] <= previous["content"]["height"]
            ):
                raise RuntimeError("Reflow geometry verification failed; restoring")
            result["geometry_verified"] = True
            if args.test_enforcement:
                result["enforcement_test"] = script.exports_sync.test_enforcement()
                time.sleep(0.8)
                corrected = script.exports_sync.inspect()
                final_nodes = by_id(corrected)
                recovered = (
                    not final_nodes["bannerLoader"]["visible"]
                    and abs(final_nodes["content"]["height"] - main_after["height"])
                    <= 1
                )
                result["enforcement_test"]["simulated_show_write_corrected"] = recovered
                if not recovered:
                    raise RuntimeError("Visibility enforcement failed; restoring")
            (output.parent / "qt-reflow-apply.json").write_text(
                json.dumps(result, indent=2), encoding="utf-8"
            )
            print(json.dumps(result, indent=2), flush=True)
            write_state(
                "APPLIED_EXPERIMENT", target_pid=args.pid, geometry_verified=True
            )
            if args.hold:
                print(
                    "Holding experimental QML reflow. Ctrl+C restores the Loader and detaches.",
                    flush=True,
                )
                try:
                    while not stop_file().exists() and not detached.is_set():
                        if (
                            parent_handle
                            and kernel.WaitForSingleObject(parent_handle, 0) == 0
                        ):
                            break
                        time.sleep(0.2)
                except KeyboardInterrupt:
                    pass
    finally:
        try:
            if args.apply and script is not None and not detached.is_set():
                try:
                    print(json.dumps(script.exports_sync.restore()), flush=True)
                    time.sleep(0.3)
                    restored = script.exports_sync.inspect()
                    (CONTROL_DIR / "qt-reflow-restored.json").write_text(
                        json.dumps(restored, indent=2), encoding="utf-8"
                    )
                    write_state("RESTORED", target_pid=args.pid)
                except Exception as error:
                    print(
                        "Restore failed; restart KakaoTalk to reset its original QML: "
                        + str(error),
                        flush=True,
                    )
                    write_state("RESTORE_FAILED", target_pid=args.pid)
                    raise
            if detached.is_set() and args.apply:
                write_state("TARGET_DETACHED", target_pid=args.pid)
        finally:
            try:
                if not detached.is_set():
                    session.detach()
            finally:
                if lock is not None:
                    lock.close()
                    stop_file().unlink(missing_ok=True)
                if parent_handle:
                    kernel.CloseHandle(parent_handle)


if __name__ == "__main__":
    main()
