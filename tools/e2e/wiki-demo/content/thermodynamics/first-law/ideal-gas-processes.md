---
id: thermodynamics/first-law/ideal-gas-processes
title: "Ideal gas processes"
summary: "Overview of isochoric, isobaric, isothermal and adiabatic processes with heat, work and energy change for each."
prerequisites: [thermodynamics/first-law/specific-heats-of-gases]
tags: [thermodynamics, ideal-gas, processes]
references:
  - title: "Physics"
    author: "Paul Peter Urone, Roger Hinrichs (OpenStax)"
    url: "https://openstax.org/details/books/physics"
    license: "CC-BY-4.0"
    note: "Ch. 12.2 \"First law of Thermodynamics: Thermal Energy and Work\": isobaric, isochoric, isothermal and adiabatic processes."
status: in-review
generated_by: ai-model
reviews: []
---
Four simple reversible processes of an ideal gas are the building blocks of thermodynamic cycles. For each, the first law $\Delta U = Q - W$ with $\Delta U = nC_V\Delta T$ gives heat and work.

## Summary

| Process | Constant | Path on $p$–$V$ | $W$ | $Q$ | $\Delta U$ |
|---|---|---|---|---|---|
| isochoric | $V$ | vertical line | $0$ | $nC_V\Delta T$ | $nC_V\Delta T$ |
| isobaric | $p$ | horizontal line | $p\,\Delta V = nR\Delta T$ | $nC_p\Delta T$ | $nC_V\Delta T$ |
| [isothermal](isothermal-process.md) | $T$ | hyperbola $pV = \text{const}$ | $nRT\ln(V_2/V_1)$ | $= W$ | $0$ |
| [adiabatic](adiabatic-process.md) | $Q = 0$ | $pV^\gamma = \text{const}$ | $-nC_V\Delta T$ | $0$ | $nC_V\Delta T$ |

![The four basic processes of an ideal gas on the $p$–$V$ diagram, starting from the same state: the adiabat is steeper than the isotherm.](../../../figures/thermodynamics/first-law/four-processes.svg)

## Remarks

- In the **isochoric** process all heat goes into internal energy.
- In the **isobaric** process a fraction $R/C_p$ of the heat goes into work: $2/5$ for a monatomic gas, $2/7$ for a diatomic gas.
- In the **isothermal** process all heat becomes work and $U$ does not change.
- In the **adiabatic** process all work comes from internal energy: an expanding gas cools, a compressed gas heats up.

All four are special cases of the [polytropic process](polytropic-process.md) $pV^k = \text{const}$, with $k = \infty, 0, 1, \gamma$ respectively.

**Example.** $1.0\unit{mol}$ of a monatomic gas at $300\unit{K}$ and $100\unit{kPa}$ is heated at constant pressure to $450\unit{K}$. $\Delta U = \frac32R\cdot150 \approx 1.87\unit{kJ}$, $W = R\cdot150 \approx 1.25\unit{kJ}$, $Q = \frac52R\cdot150 \approx 3.12\unit{kJ}$. Check: $Q - W = \Delta U$.
