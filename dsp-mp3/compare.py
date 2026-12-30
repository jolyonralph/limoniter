"""How far one decoder's samples are from another's, wherever in the sound each begins."""
import sys, numpy as np
a = np.fromfile(sys.argv[1], '<i2').astype(float)
b = np.clip(np.fromfile(sys.argv[2], '<f4').astype(float) * 32768, -32768, 32767)
n = min(len(a), len(b), 1 << 19)
size = 1 << 21
c = np.fft.irfft(np.fft.rfft(a[:n], size) * np.conj(np.fft.rfft(b[:n], size)))
s = int(np.argmax(c)); s = s - size if s > size // 2 else s
x, y = a[max(0, s):], b[max(0, -s):]
n = min(len(x), len(y))
d = np.abs(x[:n] - y[:n])
print('off by %.3f of 32768 on average and %.1f at most, in %d samples of about %.0f (begins %d later); %.2f%% by more than one' % (np.sqrt(np.mean(d ** 2)), d.max(), n, np.sqrt(np.mean(y[:n] ** 2)), s, np.mean(d > 1) * 100))
