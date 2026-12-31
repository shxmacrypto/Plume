"""Compiles src/light.hlsl into src/light.vs.bin and src/light.ps.bin, with Windows' own compiler.
To be run again after each change of light.hlsl:  python apps/snap/tests/shaders.py"""
import ctypes
import pathlib

SRC = pathlib.Path(__file__).resolve().parent.parent / "src"
d3d = ctypes.WinDLL("d3dcompiler_47.dll")


def call(blob, n, kind):
    table = ctypes.cast(ctypes.cast(blob, ctypes.POINTER(ctypes.c_void_p))[0], ctypes.POINTER(ctypes.c_void_p))
    return ctypes.WINFUNCTYPE(kind, ctypes.c_void_p)(table[n])(blob)


def data(blob):
    return ctypes.string_at(call(blob, 3, ctypes.c_void_p), call(blob, 4, ctypes.c_size_t))


code = (SRC / "light.hlsl").read_bytes()
for entry, kind, name in ((b"corners", b"vs_4_0", "light.vs.bin"), (b"light", b"ps_4_0", "light.ps.bin")):
    out, said = ctypes.c_void_p(), ctypes.c_void_p()
    r = d3d.D3DCompile(code, ctypes.c_size_t(len(code)), None, None, None, entry, kind, 1 << 15, 0, ctypes.byref(out), ctypes.byref(said))
    if said:
        print(data(said).decode(errors="replace"))
    if r:
        raise SystemExit(f"{name}: {r & 0xffffffff:08x}")
    (SRC / name).write_bytes(data(out))
    print(name, len(data(out)), "bytes")
