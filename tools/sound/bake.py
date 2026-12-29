#!/usr/bin/env python3
"""把下载来的录音切成游戏里用的几个小文件。平时不用跑，换录音时才跑一次。

    python3 tools/sound/bake.py 放录音的文件夹

文件夹里要有 VSCO-2-CE、VCSL 两个仓库，和 blanket 里那几个 .ogg，出处见 engine/assets/sound/出处.md。
要装 ffmpeg 和 numpy。结果写进 engine/assets/sound。
"""
import os, subprocess, sys
import numpy as np

SR = 32000
SRC = sys.argv[1]
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../engine/assets/sound')
NAMES = 'C C# D D# E F F# G G# A A# B'.split()


def load(path, ch):
    r = subprocess.run(['ffmpeg', '-v', 'error', '-i', os.path.join(SRC, path), '-ac', str(ch), '-ar', str(SR), '-f', 'f32le', '-'], capture_output=True, check=True)
    return np.frombuffer(r.stdout, np.float32).reshape(-1, ch).astype(np.float64)


def save(name, x, q):
    p = os.path.join(OUT, name)
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'f32le', '-ar', str(SR), '-ac', str(x.shape[1]), '-i', '-', '-map_metadata', '-1', '-fflags', '+bitexact', '-flags', '+bitexact', '-c:a', 'libvorbis', '-q:a', str(q), p], input=x.astype(np.float32).tobytes(), check=True)
    print(f'{name:14s} {len(x) / SR:6.1f} 秒 {os.path.getsize(p) / 1024:6.0f} KB')


def cut(x, lo, hi=None):
    """切掉用不着的低音和高音，边上放缓，不留振铃"""
    n = len(x)
    f = np.fft.rfftfreq(n * 2, 1 / SR)
    g = 1 / (1 + (lo / np.maximum(f, 1e-3)) ** 6)
    if hi:
        g = g / (1 + (f / hi) ** 6)
    return np.fft.irfft(np.fft.rfft(x, n * 2, axis=0) * g[:, None], n * 2, axis=0)[:n]


def smooth(x, secs):
    k = max(1, int(secs * SR))
    c = np.cumsum(np.concatenate([np.zeros(k), np.mean(x * x, axis=1)]))
    return np.sqrt(np.maximum(c[k:] - c[:-k], 0) / k)


def note(name):
    s = name.rstrip('0123456789')
    return NAMES.index(s) + 12 * (int(name[len(s):]) + 1)


def pitch(x, want):
    """实际音高，用半音编号表示。波形隔多久重复一次，只在应有的音高上下一个半音里找"""
    a = int(np.argmax(smooth(x, 0.05))) + int(0.06 * SR)
    s = x[a:a + 24000, 0]
    n, up = 1 << 17, 16
    S = np.abs(np.fft.rfft(s * np.hanning(len(s)), n)) ** 2
    # 补零放大十六倍，低音高音都量得准
    ac = np.fft.irfft(S, n * up)
    t = SR * up / (440 * 2 ** ((want - 69) / 12))
    lo, hi = int(t * 2 ** (-1 / 12)), int(t * 2 ** (1 / 12))
    return 69 + 12 * np.log2(SR * up / (lo + int(np.argmax(ac[lo:hi])) ) / 440)


def ring(x, a, b, blend):
    """a 到 b 首尾接得上：b 之前的一小段慢慢换成 a 之前的那一段"""
    a, b, k = int(a * SR), int(b * SR), int(blend * SR)
    x = x[:b].copy()
    w = np.linspace(0, np.pi / 2, k)[:, None]
    x[b - k:b] = x[b - k:b] * np.cos(w) + x[a - k:a] * np.sin(w)
    return x


VLN, VLA, CEL = 'VSCO-2-CE/Strings/Violin Section/susVib/VlnEns_susVib_%s_v%d.wav', 'VSCO-2-CE/Strings/Viola Section/susvib/ViolaEns_susvib_%s_v%d_1.wav', 'VSCO-2-CE/Strings/Cello Section/susvib/susvib_%s_v%d_1.wav'
CB, SP = 'VSCO-2-CE/Strings/Solo Contrabass/Pizz/BKCtbss_Pizz_%s_v%d_rr1.wav', 'VSCO-2-CE/Strings/Cello Section/spic/spic_%s_v%d_RR1.wav'
FL, HN = 'VSCO-2-CE/Woodwinds/Flute/susvib/LDFlute_susvib_%s_v%d_1.wav', 'VSCO-2-CE/Brass/F Horn/sus/MOHorn_sus_%s_v%d_1.wav'
HARP, CHIME = 'VSCO-2-CE/Strings/Harp/KSHarp_%s_mf.wav', 'VCSL/Idiophones/Struck Idiophones/Hand Chimes/sus_%s_r01_main.wav'
PERC, SHAKE = 'VSCO-2-CE/Percussion/%s_Sum.wav', 'VCSL/Idiophones/Struck Idiophones/Shaker, Small/Mid_%s.wav'

# 乐器：文件、实际音高、留几秒；长音的多留一圈可以接着转的
LONG = 5.0
TAKES = {
    'thumb': [(HARP % n, n, 3.2) for n in ('G3', 'D4', 'A4', 'E5', 'B5', 'F6')],
    'chime': [(CHIME % f, n, 4.5) for f, n in (('D3', 'D4'), ('A#3', 'A#4'), ('F#4', 'F#5'), ('D5', 'D6'), ('A#5', 'A#6'))],
    'flute': [(FL % (f, 1), n, 0) for f, n in (('C3', 'C4'), ('A3', 'A4'), ('E4', 'E5'), ('A4', 'A5'), ('E5', 'E6'))],
    'strings': [(CEL % ('D2', 1), 'D3', 0), (VLN % ('G2', 2), 'G3', 0), (VLN % ('D3', 2), 'D4', 0), (VLN % ('A3', 2), 'A4', 0), (VLN % ('E4', 2), 'E5', 0), (VLN % ('B4', 2), 'B5', 0)],
    'pad': [(VLA % (f, 1), n, 0) for f, n in (('D2', 'D3'), ('B2', 'B3'), ('F3', 'F4'), ('C4', 'C5'), ('G4', 'G5'))],
    'horn': [(HN % (f, v), n, 0) for f, v, n in (('G1', 2, 'G2'), ('F2', 2, 'F3'), ('A2', 2, 'A3'), ('C3', 2, 'C4'), ('D4', 1, 'D5'))],
    'bass': [(CB % (f, v), n, 2.4) for f, v, n in (('C1', 3, 'C2'), ('E1', 3, 'E2'), ('A1', 1, 'A2'), ('C#2', 1, 'C#3'), ('E2', 1, 'E3'))],
    'pulse': [(SP % (f, 2), n, 0.7) for f, n in (('C1', 'C2'), ('G1', 'G2'), ('B1', 'B2'), ('F2', 'F3'))],
    # 鼓不分音高，写的是谱子里哪个音用它
    'drum': [(PERC % 'BDrumNewhit_v4_rr1', 'A1', 1.6), (PERC % 'Tumba-HitN_v2_rr1', 'E2', 0.8)],
    'tick': [(SHAKE % f, 'C4', 0.25) for f in ('ShakerHighFaster_Down_rr1', 'ShakerHighFaster_Up_rr1', 'ShakerHighFaster_Down_rr2', 'ShakerHighFaster_Up_rr2')],
}


def takes():
    all_, rows, at = [], [], 0
    gap = np.zeros((int(0.05 * SR), 1))
    for tool, list_ in TAKES.items():
        for path, name, secs in list_:
            x = load(path, 1)
            want = note(name)
            if tool == 'tick':
                x, root = cut(x, 900), want
            elif tool == 'drum':
                x, root = cut(x, 32), want
            else:
                # 铺底的长音柔一点，别抢旋律
                x = cut(x, 0.6 * 440 * 2 ** ((want - 69) / 12), {'pad': 2400, 'strings': 6500}.get(tool))
                root = pitch(x, want)
            e = smooth(x, 0.01)
            top = e.max()
            # 从响起来的那一刻算起，前面留几毫秒
            a = max(0, int(np.argmax(e > top * (0.10 if secs == 0 else 0.06))) - int(0.012 * SR))
            x = x[a:]
            lo = hi = 0
            if secs == 0:
                x = x[:int(LONG * SR)]
                x = x / np.sqrt(np.mean(x[int(0.4 * SR):int(2.5 * SR)] ** 2)) * 0.13
                lo, hi = int(2.0 * SR), int(4.6 * SR)
                x = ring(x, 2.0, 4.6, 0.6)
            else:
                x = x[:int(secs * SR)].copy()
                k = min(len(x), int(secs * SR * 0.45))
                x[-k:] *= (np.cos(np.linspace(0, np.pi, k)) * 0.5 + 0.5)[:, None]
                x = x / smooth(x, 0.06).max() * 0.2
            x = x * min(1, 0.95 / np.abs(x).max())
            x[:160] *= np.linspace(0, 1, 160)[:, None]
            rows.append(f'{tool} {root:.2f} {at} {len(x)} {lo} {hi}')
            all_ += [x, gap]
            at += len(x) + len(gap)
    save('music.ogg', np.concatenate(all_), 3)
    with open(os.path.join(OUT, 'music.txt'), 'w') as f:
        f.write('# 乐器 音高（半音编号） 从第几个采样起 多长 转圈从哪里 到哪里。由 tools/sound/bake.py 写出\n' + '\n'.join(rows) + '\n')


# 环境声：文件、从第几秒起、转一圈几秒、接头几秒、低音切到多少
BEDS = {
    'wind': ('blanket/wind.ogg', 0.2, 12.4, 2.0, 45),
    'sea': ('blanket/waves.ogg', 7.0, 44.0, 3.0, 45),
    'brook': ('blanket/stream.ogg', 30.0, 22.0, 2.0, 220),
    'rain': ('blanket/rain.ogg', 80.0, 24.0, 2.0, 180),
    'birds': ('blanket/birds.ogg', 50.0, 62.0, 2.0, 1500),
    'crickets': ('blanket/summer-night.ogg', 2.0, 24.0, 1.5, 1800),
}


def beds():
    for name, (path, a, secs, blend, lo) in BEDS.items():
        x = cut(load(path, 2), lo)[int(a * SR):]
        x = ring(x, blend, blend + secs, blend)[int(blend * SR):]
        x = x / np.sqrt(np.mean(x ** 2)) * 0.1
        top = np.abs(x).max()
        if top > 0.5:
            # 雨点正好砸在话筒边上的那几下太扎耳朵，压一压
            x = np.tanh(x / 0.42) * 0.42
        save(name + '.ogg', x, 2)


os.makedirs(OUT, exist_ok=True)
takes()
beds()
