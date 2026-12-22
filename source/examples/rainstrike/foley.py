"""Rebuild Rainstrike's original mono 48 kHz one-shots. Requires NumPy and SciPy."""
from pathlib import Path
import numpy as np
from scipy import signal
from scipy.io.wavfile import write

out = Path(__file__).parent / 'audio'
out.mkdir(parents=True, exist_ok=True)
sr = 48000
rng = np.random.default_rng(815)
t = np.arange(sr) / sr
pi = np.pi
rand = rng.uniform


def noise(lo, hi):
    data = signal.sosfilt(signal.butter(2, [lo, hi], btype='bandpass', fs=sr, output='sos'),
                         rng.normal(size=len(t)))
    return data / data.std()


def decay(tau, attack=.0006):
    return (1 - np.exp(-t/attack)) * np.exp(-t/tau)


def thump(high, low, tau, drop=.018):
    return np.sin(2*pi*(low*t + (high-low)*drop*(1-np.exp(-t/drop)))) * decay(tau)


def delay(x, dt):
    offset = int(dt*sr)
    return np.pad(x, (offset,0))[:len(x)]


def air(length, pitch=1):
    u = t / length
    gust = noise(140*pitch, 600*pitch)*np.exp(-22*(u-.42)**2)
    gust += .63*noise(440*pitch, 1180*pitch)*np.exp(-42*(u-.52)**2)
    gust += .27*noise(1500*pitch, 4800*pitch)*np.exp(-31*(u-.58)**2)
    return gust * np.sin(pi*np.minimum(u, 1))**1.4


def cloth():
    x = noise(700, 4000)*decay(.05, .006)
    for _ in range(9):
        x += delay(noise(1200, 7800)*decay(.004), rand(.003, .079))
    return x


def save(name, x, peak, duration):
    # Short, asymmetrical early reflections, no sustained reverb or music.
    sig = np.tanh(x) + .11*delay(x, .031) - .064*delay(x, .049) + .046*delay(x, .073)
    sig = signal.sosfilt(signal.butter(2, 46, btype='highpass', fs=sr, output='sos'),sig)
    # Round off the short, bright cracks before normalising individual hits.
    mellow = signal.sosfilt(signal.butter(1, 2100, fs=sr, output='sos'), sig)
    sig = .46*sig + .54*mellow
    peak *= {'slam': .72, 'parry': .75, 'kick': .85, 'cross': .9}.get(name, 1.)
    sig = sig[:round(duration*sr)]
    sig[-720:] *= np.linspace(1,0,720)
    write(out / (name+'.wav'), sr, (sig / np.max(np.abs(sig))*peak*32767).astype('<i2'))


def strike(scale, weight):
    # Low body resonance, compact midrange knock and a staggered leather crack.
    x = 1.65*thump(242*scale, 71*scale, .045*weight)
    x += .81*noise(92*scale, 340*scale)*decay(.043*weight,.002)
    x += .75*noise(390*scale, 1150*scale)*decay(.023)
    x += .65*noise(1400, 7600)*decay(.009)
    x += delay(.63*noise(960, 4500)*decay(.014), .008)
    x += delay(.19*cloth(), .013)
    return x


for name, pitch, body, peak in [('jab',1.45,.78,.45),('cross',1.14,1,.49),
                                ('palm',.98,1.3,.52),('kick',.85,1.55,.59)]:
    save(name, strike(pitch,body),peak,.46)
save('block', .7*strike(1.7,.7) + .4*noise(350,620)*decay(.05), .37,.31)
chime = sum(np.sin(2*pi*f*t)*decay(d,.0003)*v for f,d,v in
            [(1060,.125,.32),(1610,.089,.2),(2844,.102,.15),(4270,.064,.11),(6100,.031,.06)])
save('parry', .48*strike(1.23,.7)+chime+.8*noise(2200,8000)*decay(.013),.51,.59)
save('swish', .75*air(.16,1.3), .16,.23)
save('sweep', .71*air(.3,.84)+.21*delay(cloth(),.095), .23,.41)
save('dash', .52*air(.32,.68)+.17*cloth()+delay(.22*noise(1900,6800)*decay(.054),.18),.22,.44)
save('grab', .56*strike(1.6,.59)+.55*cloth()+.68*delay(air(.46,.78),.2),.32,.76)
water = noise(1700,6900)*decay(.086,.015)
for _ in range(27):
    water += delay(noise(2300,7600)*decay(.005),rand(.02,.23))
save('slam', strike(.82,1.64)+delay(.76*strike(1.2,.7),.043)+.21*water,.62,.56)
save('fall', .66*strike(.82,1.4)+.15*water,.32,.49)


spin = np.sin(2*pi*(920*t-610*t*t)) * np.sin(2*pi*12*t)**2 * decay(.23,.044)
save('disc', .35*air(.38,1.6)+.52*spin+delay(.36*air(.28,1.2),.39),.28,.78)
