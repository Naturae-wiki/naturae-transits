---
id: mechanics/oscillations/superposition-of-harmonic-motions
title: "Superposition of harmonic motions"
summary: "Adding oscillations along the same line (beats) and along perpendicular lines (Lissajous figures)."
prerequisites: [mechanics/oscillations/harmonic-oscillator]
tags: [oscillations, superposition]
status: ai-draft
generated_by: ai-model
reviews: []
---
Because the equation of the [harmonic oscillator](harmonic-oscillator.md) is linear, the sum of two solutions is a solution. Combining harmonic motions explains beats, Lissajous figures and, by extension, the analysis of any periodic motion into harmonics.

## Same direction, same frequency

$$
A_1\cos(\omega t + \varphi_1) + A_2\cos(\omega t + \varphi_2) = A\cos(\omega t + \varphi)
$$

is again harmonic with the same frequency. Representing each term as a rotating vector (a **phasor**) of length $A_i$ at angle $\omega t + \varphi_i$, the sum is the vector sum:

$$
A^2 = A_1^2 + A_2^2 + 2A_1A_2\cos(\varphi_2 - \varphi_1)
$$

In phase the amplitudes add, in antiphase they subtract.

## Same direction, different frequencies: beats

For equal amplitudes and nearby frequencies $\omega_1$, $\omega_2$:

$$
A\cos\omega_1t + A\cos\omega_2t = 2A\cos\left(\frac{\omega_1 - \omega_2}{2}t\right)\cos\left(\frac{\omega_1 + \omega_2}{2}t\right)
$$

A fast oscillation at the average frequency is modulated by a slow envelope. The loudness, proportional to the square of the envelope, rises and falls at the **beat frequency**

$$
f_\text{beat} = |f_1 - f_2|
$$

Musicians tune instruments by eliminating beats: two strings at $440$ and $442\unit{Hz}$ beat twice per second.

![Beats: the sum of two oscillations of slightly different frequencies is a fast oscillation whose amplitude is modulated by a slow envelope.](../../../figures/mechanics/oscillations/beats.svg)

## Perpendicular directions: Lissajous figures

A point with $x = A\cos(\omega_xt)$ and $y = B\cos(\omega_yt + \delta)$ moves along a curve in the plane:

- $\omega_x = \omega_y$: an ellipse, degenerating to a straight line for $\delta = 0$ or $\pi$ and becoming a circle for $A = B$, $\delta = \pm\pi/2$;
- $\omega_x/\omega_y$ rational: a closed curve, a **Lissajous figure**, whose shape shows the frequency ratio;
- irrational ratio: the curve never closes and fills a rectangle.

Lissajous figures on an oscilloscope were once the standard way to compare frequencies.

![Lissajous figures for frequency ratios 1:1, 1:2 and 2:3 with a phase difference of $\pi/4$.](../../../figures/mechanics/oscillations/lissajous.svg)

## Toward Fourier analysis

Any periodic motion of period $T$ can be written as a sum of harmonic motions with frequencies $n/T$: this is the [Fourier series](../../analysis/fourier-analysis-and-transforms/fourier-series.md). The superposition principle then lets one solve linear oscillators with any periodic driving force, harmonic by harmonic.
