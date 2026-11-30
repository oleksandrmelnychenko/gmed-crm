import asyncio
import json
import os
import signal
import subprocess
import sys

import psutil


class ParseFailed(Exception):
    pass


# Explicit non-secret allowlist for the disposable document worker.
# INVOICE_PARSER_API_KEY and unrelated parent environment variables never enter
# the untrusted PDF/image/XML parsing child process.
_WORKER_ENV_ALLOWLIST = frozenset(
    {
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "TMPDIR",
        "TEMP",
        "TMP",
        "LD_LIBRARY_PATH",
        "DYLD_LIBRARY_PATH",
        "PYTHONPATH",
        "PYTHONHOME",
        "PYTHONNOUSERSITE",
        "PYTHONUTF8",
        "VIRTUAL_ENV",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "PROGRAMDATA",
        "HOMEDRIVE",
        "HOMEPATH",
        "TESSDATA_PREFIX",
        "INVOICE_PARSER_TEMPLATE_DIR",
        "INVOICE_PARSER_MAX_FILE_BYTES",
        "OMP_NUM_THREADS",
        "OPENBLAS_NUM_THREADS",
        "MKL_NUM_THREADS",
        "VECLIB_MAXIMUM_THREADS",
        "NUMEXPR_NUM_THREADS",
    }
)


def sanitized_worker_env() -> dict[str, str]:
    env = {
        key: value
        for key, value in os.environ.items()
        if key in _WORKER_ENV_ALLOWLIST or key.startswith("PARSER_")
    }
    env["OMP_THREAD_LIMIT"] = "1"
    return env


def kill_windows_tree(pid: int) -> None:
    # taskkill /T uses process enumeration that can fail in restricted Windows
    # sessions. psutil uses native APIs and checks process identity before kill.
    try:
        parent = psutil.Process(pid)
        parent.suspend()
        children = parent.children(recursive=True)
        for child in children:
            try:
                child.suspend()
            except psutil.NoSuchProcess:
                pass
        # Include children started just before the first suspension.
        for child in reversed(parent.children(recursive=True)):
            try:
                child.kill()
            except psutil.NoSuchProcess:
                pass
        parent.kill()
    except psutil.NoSuchProcess:
        pass


async def stop_process(process) -> None:
    if os.name == "nt":
        await asyncio.to_thread(kill_windows_tree, process.pid)
    else:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    await process.wait()


async def run_worker(data: bytes, mime: str) -> dict:
    options = {"start_new_session": True} if os.name != "nt" else {
        "creationflags": subprocess.CREATE_NO_WINDOW,
    }
    try:
        process = await asyncio.create_subprocess_exec(
            sys.executable, "-m", "invoice_parser.worker", mime,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            env=sanitized_worker_env(),
            **options,
        )
    except OSError as exc:
        raise ParseFailed() from exc
    try:
        output, _ = await process.communicate(data)
    except BaseException:
        await asyncio.shield(stop_process(process))
        raise
    if process.returncode != 0 or len(output) > 4 * 1024 * 1024:
        raise ParseFailed()
    try:
        result = json.loads(output)
        if not isinstance(result, dict) or result.get("requires_review") is not True:
            raise ValueError()
        return result
    except (ValueError, UnicodeDecodeError) as exc:
        raise ParseFailed() from exc
