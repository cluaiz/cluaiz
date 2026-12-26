# win-proxy.py <program folder>...: puts throw.cpp in front of llama.dll and mtmd.dll of each folder. Every export goes to
# the real library, but for the functions in throw.cpp.
import os, re, subprocess, sys
VC = r'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat'; L = r'T:\src\cluaiz\engine\llama\llama.cpp'; W = r'T:\r186\tmp'
def vc(cmd):
    open(W + r'\p.cmd', 'w').write(f'@call "{VC}" >nul\n@{cmd}\n'); r = subprocess.run(['cmd', '/c', W + r'\p.cmd'], capture_output=True, text=True, cwd=W)
    if r.returncode: raise SystemExit(r.stdout[-3000:] + r.stderr[-2000:])
    return r.stdout
own = set(re.findall(r'^EX .*?\b((?:llama|mtmd)_\w+)\(', open(r'T:\r186\throw.cpp').read(), re.M))
for d in sys.argv[1:]:
    for lib in ('llama', 'mtmd'):
        real = f'{d}\\{lib}_real.dll'
        if not os.path.exists(real): os.rename(f'{d}\\{lib}.dll', real)
        names = [m.group(1) for m in re.finditer(r'^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]{8}\s+(\S+)', vc(f'dumpbin /nologo /exports "{real}"'), re.M)]
        open(f'{W}\\{lib}.rsp', 'w').write(''.join(f'/EXPORT:{n}={lib}_real.{n}\n' for n in names if n not in own))
        vc(f'cl /nologo /c /EHs /O2 /MD /std:c++17 /DLLAMA_BUILD /DLLAMA_SHARED /DPROXY_{lib.upper()} /I{L}\\include /I{L}\\ggml\\include /I{L}\\tools\\mtmd T:\\r186\\throw.cpp /Fo:{lib}.obj')
        open(f'{W}\\{lib}_real.def', 'w').write(f'LIBRARY {lib}_real.dll\nEXPORTS\n' + ''.join(f'  {n}\n' for n in names if n not in own))
        vc(f'lib /nologo /machine:x64 /def:{lib}_real.def /out:{lib}_real.lib')  # the linker asks for the forwarded names
        vc(f'link /nologo /DLL /OUT:"{d}\\{lib}.dll" {lib}.obj {lib}_real.lib @{lib}.rsp')
        print(d, lib, len(names), 'exports,', len([n for n in names if n in own]), 'of them throw')
