---
id: thermodynamics/second-law/clausius-statement
title: "Clausius statement"
summary: "Heat cannot flow spontaneously from a colder to a hotter body."
prerequisites: [thermodynamics/second-law/refrigerators-and-heat-pumps]
tags: [thermodynamics, second-law]
references:
  - title: "Physics"
    author: "Paul Peter Urone, Roger Hinrichs (OpenStax)"
    url: "https://openstax.org/details/books/physics"
    license: "CC-BY-4.0"
    note: "Ch. 12.3 \"Second Law of Thermodynamics: Entropy\": heat flows spontaneously from hot to cold."
status: reviewed
generated_by: ai-model
reviews:
  - by: "A. Reviewer"
    date: "2026-12-01"
---
The **Clausius statement** of the second law of thermodynamics:

> It is impossible to construct a device that, operating in a cycle, produces no effect other than the transfer of heat from a colder body to a hotter body.

Heat flows spontaneously from hot to cold. Making it flow the other way, as a refrigerator does, always requires some work (or some other compensating change) from outside.

## Meaning

The statement does not say heat **cannot** go from cold to hot; [refrigerators](refrigerators-and-heat-pumps.md) do this every day. It says that this cannot be the **only** result of a cyclic process: the refrigerator needs work, which ends up as additional heat delivered to the hot side.

It gives the direction of time to thermal processes. A cup of tea cools in a room; the room never spontaneously heats the tea while itself cooling, though energy conservation would allow it.

## Defining "hotter"

The [zeroth law](../temperature-and-heat/zeroth-law.md) only defines equality of temperatures. The Clausius statement gives temperatures an order: body A is hotter than B if heat flows spontaneously from A to B when they are put in contact.

## Equivalence with Kelvin–Planck

A device violating the Clausius statement could be combined with an ordinary engine to violate the [Kelvin–Planck statement](kelvin-planck-statement.md), and vice versa: the two are equivalent formulations of the same law ([equivalence of the two statements](equivalence-of-the-statements-of-the-second-law.md)).

## In terms of entropy

When heat $Q$ flows from a body at $T_h$ to one at $T_c$, the total entropy changes by

$$
\Delta S = \frac{Q}{T_c} - \frac{Q}{T_h} > 0 \qquad (T_h > T_c)
$$

Reversing the flow would decrease the entropy of an isolated system, which the [principle of increase of entropy](principle-of-increase-of-entropy.md) forbids.
