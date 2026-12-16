---
id: analysis/fourier-analysis-and-transforms/fourier-series
title: Fourier series
summary: Expansion of a periodic function in sines and cosines, with convergence properties.
prerequisites: [algebra/linear-algebra/inner-product]
tags: [fourier, series, periodic-functions]
status: reviewed
generated_by: ai-model
reviews:
  - by: "A. Reviewer"
    date: "2026-12-01"
---

A Fourier series writes a periodic function as a sum of sines and cosines whose frequencies are integer multiples of a fundamental one. It works because these oscillations are mutually orthogonal under the [inner product](../../algebra/linear-algebra/inner-product.md) $\langle f,g\rangle=\int_0^T f^*g\,\dd t$, so each coefficient is found by a projection, exactly as components of a vector are found with a basis. Physics uses it for vibrating strings, heat conduction in a bar, periodic driving forces and the spectrum of any repeating signal.

## Definition and coefficients

Let $f(t)$ have period $T$ and set $\omega_0 = 2\pi/T$. The complex form of the series is

$$
f(t) = \sum_{n=-\infty}^{\infty} c_n\, e^{\mathrm{i} n\omega_0 t}, \qquad c_n = \frac{1}{T}\int_0^T f(t)\, e^{-\mathrm{i} n\omega_0 t}\,\dd t .
$$

The coefficients follow from the orthogonality relation $\frac1T\int_0^T e^{\mathrm{i}(m-n)\omega_0 t}\dd t=\delta_{mn}$. For real $f$ one can use the equivalent real form

$$
f(t) = \frac{a_0}{2} + \sum_{n=1}^\infty \left[a_n\cos(n\omega_0 t) + b_n \sin(n\omega_0 t)\right],\quad a_n=\frac{2}{T}\int_0^T f\cos(n\omega_0 t)\,\dd t,\quad b_n=\frac{2}{T}\int_0^T f\sin(n\omega_0 t)\,\dd t .
$$

Here $a_0/2$ is the mean value of $f$. If $f$ is even all $b_n$ vanish; if $f$ is odd all $a_n$ vanish. The coefficients have the same dimensions as $f$.

## Convergence

If $f$ is piecewise smooth, the partial sums $S_N(t)=\sum_{n=-N}^{N}c_n e^{\mathrm{i}n\omega_0 t}$ converge at every point to $\tfrac12\left[f(t^+)+f(t^-)\right]$: to $f(t)$ where $f$ is continuous, and to the midpoint of the jump where it is not. Near a jump the partial sums overshoot by about $9\%$ of the jump height, and the overshoot does not shrink as $N$ grows; it only narrows. This is the Gibbs phenomenon. The smoother $f$ is, the faster $c_n$ decays: a jump gives $c_n\sim 1/n$, a continuous function with a kink gives $c_n\sim 1/n^2$. In the mean-square sense, $\int_0^T|f-S_N|^2\dd t\to 0$ for every square-integrable $f$ (see [Parseval and Plancherel](parseval-and-plancherel-theorems.md)).

## Worked example: the square wave

Take period $T$ and $f(t)=+1$ for $0<t<T/2$, $f(t)=-1$ for $T/2<t<T$. The function is odd about $t=0$, so only $b_n$ survive:

$$
b_n=\frac{2}{T}\left[\int_0^{T/2}\sin(n\omega_0 t)\,\dd t-\int_{T/2}^{T}\sin(n\omega_0 t)\,\dd t\right]=\frac{2\,(1-\cos n\pi)}{n\pi}=\begin{cases}\dfrac{4}{n\pi}& n \text{ odd}\\[4pt] 0 & n\text{ even.}\end{cases}
$$

Hence $f(t)=\frac{4}{\pi}\left[\sin\omega_0 t+\tfrac13\sin 3\omega_0 t+\tfrac15\sin 5\omega_0 t+\dots\right]$. The fundamental has amplitude $4/\pi\approx 1.273$, larger than the wave itself. Check at $t=T/4$, where $f=1$: the sines equal $1,-1,1,\dots$ and the series gives $\frac4\pi\left(1-\frac13+\frac15-\dots\right)=\frac4\pi\cdot\frac\pi4=1$. At the jump $t=0$ every term is zero, matching the midpoint value $0$. The overshoot just after the jump reaches about $1.179$, that is $0.0895\times 2\approx0.179$ above the final level $1$ (about $9\%$ of the jump height $2$).

## Limits and extensions

A function defined on a finite interval $[0,L]$ can be extended periodically (or as an odd or even function) to give a sine or cosine series, which is how boundary conditions are handled in separation of variables. Letting $T\to\infty$ turns the discrete frequencies $n\omega_0$ into a continuum and the sum into an integral, leading to the [Fourier transform](fourier-transform.md).
