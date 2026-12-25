"""Puts together what `smooth --hear` needs, and tries it: voice.py <library> <model> <smooth.exe>. Leaves voice.zip."""
import hashlib, json, os, pathlib, re, shutil, struct, subprocess, sys, wave, zipfile

lib, model, exe = map(pathlib.Path, sys.argv[1:4])
rust = pathlib.Path("crates/platform/src/hear.rs").read_text(encoding="utf-8")
files = re.findall(r'\("([^"]+)", "([0-9a-f]{64})"\)', rust)
assert len(files) == 7, files

out = pathlib.Path("voice")
out.mkdir()
for name, want in files:
    src = (lib / "lib" if name.endswith(".dll") else model) / name
    with open(src, "rb") as f:
        got = hashlib.file_digest(f, "sha256").hexdigest()
    assert got == want, f"{name}: {got} instead of {want}"
    shutil.copy(src, out / name)
(out / "NOTICE.txt").write_text(
    """Speech recognition for Smooth. Unchanged copies of:

sherpa-onnx 2.0.4 (sherpa-onnx-c-api.dll), by the sherpa-onnx authors, Apache License 2.0
  https://github.com/k2-fsa/sherpa-onnx, https://www.apache.org/licenses/LICENSE-2.0
ONNX Runtime (onnxruntime.dll), Copyright (c) Microsoft Corporation, MIT License
  https://github.com/microsoft/onnxruntime, https://github.com/microsoft/onnxruntime/blob/main/LICENSE
Parakeet TDT 0.6B v3 (*.onnx, encoder.int8.weights, tokens.txt), by NVIDIA, Creative Commons Attribution 4.0
  https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3, https://creativecommons.org/licenses/by/4.0/
  Converted to ONNX with 8-bit numbers by the sherpa-onnx authors.
""",
    encoding="utf-8",
)


def samples(path):
    with wave.open(str(path)) as w:
        rate, b = w.getframerate(), w.readframes(w.getnframes())
        assert w.getsampwidth() == 2 and w.getnchannels() == 1
    s = struct.unpack(f"<{len(b) // 2}h", b)
    return [s[int(i * rate / 16000)] / 32768 for i in range(len(s) * 16000 // rate)]


p = subprocess.Popen([str(exe), "--hear", str(out.resolve())], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
while (line := p.stdout.readline()).strip() != b"ready":
    assert line, f"it ended with {p.wait()}"
for wav in ["fr", "en"]:
    s = samples(model / "test_wavs" / f"{wav}.wav")
    p.stdin.write(struct.pack(f"<I{len(s)}f", len(s), *s))
    p.stdin.flush()
    line = p.stdout.readline()
    assert line, f"it ended with {p.wait()}"
    text = json.loads(line)["text"]
    print(wav, ascii(text), flush=True)
    assert len(text.split()) > 5
p.stdin.close()
assert p.wait(30) == 0

with zipfile.ZipFile("voice.zip", "w", zipfile.ZIP_DEFLATED) as z:
    for f in sorted(out.iterdir()):
        z.write(f, f.name)
print(os.path.getsize("voice.zip") >> 20, "MB")
# Windows' own tar is what unpacks it later.
back = pathlib.Path("back")
back.mkdir()
if os.name == "nt":
    subprocess.run([os.path.join(os.environ["SystemRoot"], "System32", "tar.exe"), "-xf", "voice.zip", "-C", "back"], check=True)
    assert all((back / n).stat().st_size == (out / n).stat().st_size for n, _ in files)
