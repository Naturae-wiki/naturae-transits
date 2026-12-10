---
id: astrophysics/observational-foundations/celestial-coordinates
title: "Celestial coordinates"
summary: "Coordinate systems on the celestial sphere, such as equatorial and galactic coordinates, used to locate objects in the sky."
prerequisites: []
tags: [astrometry, celestial-sphere, coordinate-systems, spherical-trigonometry]
references:
  - title: "Celestial coordinate system"
    author: "Wikipedia contributors"
    url: "https://en.wikipedia.org/wiki/Celestial_coordinate_system"
    license: "CC-BY-SA-4.0"
    note: "Table of systems; hour angle from sidereal time; equatorial to horizontal formulas; atan2 for longitudes."
  - title: "Equatorial coordinate system"
    author: "Wikipedia contributors"
    url: "https://en.wikipedia.org/wiki/Equatorial_coordinate_system"
    license: "CC-BY-SA-4.0"
    note: "Definitions of right ascension, declination and hour angle; J2000.0 equinox."
  - title: "Galactic coordinate system"
    author: "Wikipedia contributors"
    url: "https://en.wikipedia.org/wiki/Galactic_coordinate_system"
    license: "CC-BY-SA-4.0"
    note: "J2000 positions of the north galactic pole and the galactic centre, galactic longitude of the north celestial pole, conversion formulas, the 1958 IAU definition from the 21 cm line."
  - title: "Angular distance"
    author: "Wikipedia contributors"
    url: "https://en.wikipedia.org/wiki/Angular_distance"
    license: "CC-BY-SA-4.0"
    note: "Separation of two points from their right ascensions and declinations, and its small-angle form with the cos(delta) factor."
  - title: "Axial precession"
    author: "Wikipedia contributors"
    url: "https://en.wikipedia.org/wiki/Axial_precession"
    license: "CC-BY-SA-4.0"
    note: "General precession of about 50.3 arcseconds per year; obliquity 23.439 degrees at J2000."
  - title: "Sirius"
    author: "Wikipedia contributors"
    url: "https://en.wikipedia.org/wiki/Sirius"
    license: "CC-BY-SA-4.0"
    note: "J2000 right ascension and declination of Sirius A, used in the worked example."
status: ai-draft
generated_by: ai-model
reviews: []
---
Look up at night and every star seems fixed to the inside of a huge dome. Their distances are wildly different, but to locate an object we only need its **direction**, and a direction is a point on a sphere. Astronomers therefore picture the **celestial sphere**: a sphere of arbitrary radius centred on the observer, onto which every object is projected along the line of sight. Fixing a point on it takes two angles, exactly as latitude and longitude fix a place on Earth. A **celestial coordinate system** is a choice of which great circle plays the role of the equator and where longitude starts; different choices suit different questions, and all of them are rotations of one another.

## The celestial sphere and the recipe for a coordinate system

Every system on the sphere is built the same way:

1. Choose a **fundamental plane** through the centre. It cuts the sphere in a great circle, the system's equator, and its perpendicular through the centre meets the sphere at two **poles**.
2. The **latitude-like angle** of a point is its angle above ($+$) or below ($-$) the fundamental plane, from $-90^\circ$ to $+90^\circ$.
3. Choose a **zero point** on the equator and a **sense**. The **longitude-like angle** is measured along the equator from the zero point to the great circle that runs from the pole through the object, from $0^\circ$ to $360^\circ$.

With latitude $\beta$ and longitude $\lambda$, the unit vector towards the object has [components](../../geometry/vector-algebra/vector-components.md)

$$
\vers{s} = \cos\beta\cos\lambda\,\vers{x} + \cos\beta\sin\lambda\,\vers{y} + \sin\beta\,\vers{z},
$$

with $\vers{x}$ towards the zero point, $\vers{z}$ towards the pole and $\vers{y}$ completing the set, $90^\circ$ along the equator in the sense of increasing $\lambda$. These are [spherical coordinates](../../geometry/vector-and-tensor-calculus/curvilinear-coordinates.md) with $r = 1$ and the polar angle replaced by $90^\circ - \beta$. The angles are dimensionless; the radius never enters.

## Horizontal and equatorial coordinates

**Horizontal coordinates** use the observer's horizon as fundamental plane. The pole above is the **zenith**. The latitude-like angle is the **altitude** $a$; the longitude-like angle is the **azimuth** $A$, here measured from the north point through east ($0^\circ$ north, $90^\circ$ east, $180^\circ$ south). The great circle through the zenith and the celestial poles is the **meridian**. Horizontal coordinates answer "where do I point the telescope right now?", but they belong to one place and one instant: as Earth turns, every star's altitude and azimuth change.

**Equatorial coordinates** fix that by using Earth's equatorial plane, extended to the sky as the **celestial equator**. Its poles are the north and south **celestial poles**, the points the sky appears to turn about. The latitude-like angle is the **declination** $\delta$. The zero of longitude is the **March equinox**, where the Sun crosses the celestial equator going north, and the longitude-like angle is the **right ascension** $\alpha$, measured **eastward** and traditionally given in hours, minutes and seconds, with

$$
1\ \mathrm{h} = 15^\circ,\qquad 1\ \mathrm{min} = 15',\qquad 1\ \mathrm{s} = 15''.
$$

The great circle from the pole through a star is its **hour circle**. Because both the equator and the equinox turn with the sky, a star's $(\alpha,\delta)$ stay the same all night and from every site, which is why catalogues list them.

![The celestial sphere centred on Earth: the celestial equator, the ecliptic inclined to it, the March equinox where they cross, and a star whose right ascension $\alpha$ is measured eastward along the equator from the equinox and whose declination $\delta$ is measured along its hour circle](../../../figures/astrophysics/observational-foundations/equatorial-coordinates.svg)

The bridge between the two is the **hour angle** $H$, the angle along the equator from the meridian **westward** to the star's hour circle. It grows by $24\ \mathrm{h}$ in one **sidereal day** (about $23\ \mathrm{h}\,56\ \mathrm{min}\,4\ \mathrm{s}$, one turn of Earth relative to the stars). The **local sidereal time** (LST) is the hour angle of the March equinox; since $\alpha$ is counted eastward from the equinox and $H$ westward from the meridian,

$$
H = \mathrm{LST} - \alpha .
$$

A star crosses the meridian (it **transits**) when $\mathrm{LST} = \alpha$.

## Ecliptic and galactic coordinates

**Ecliptic coordinates** $(\lambda, \beta)$ take the plane of Earth's orbit, the **ecliptic**, as fundamental plane, with longitude again counted from the March equinox. The ecliptic is tilted to the celestial equator by the **obliquity** $\varepsilon \approx 23.44^\circ$. The Sun moves along the ecliptic and the planets stay near it, so this system suits the Solar System.

**Galactic coordinates** $(l, b)$ take the plane of the Milky Way as fundamental plane and put $l = 0$ towards the galactic centre, in Sagittarius. The present system was adopted by the International Astronomical Union in 1958 from radio maps of neutral hydrogen. In J2000 equatorial coordinates the north galactic pole lies at $\alpha_\text{NGP} \approx 192.86^\circ$ ($12\ \mathrm{h}\,51.4\ \mathrm{min}$), $\delta_\text{NGP} \approx +27.13^\circ$, and the north celestial pole has galactic longitude $l_\text{NCP} \approx 122.93^\circ$. Low $|b|$ means "in the disc of our Galaxy", which is why this system is used for the structure of the Milky Way.

## Changing from one system to another

Since all these systems share the centre and differ only in orientation, converting is a rotation. The cleanest way is to write $\vers{s}$ in the old frame, write the new axes in the old frame, and take [dot products](../../geometry/vector-algebra/dot-product.md): each component of $\vers{s}$ along a new unit axis is $\vers{s}$ dotted with that axis.

Take equatorial to horizontal for an observer at geographic latitude $\varphi$. As the meridian section below shows, the celestial pole stands at altitude $\varphi$ above the north point. Use the hour-angle frame: $\vers{P}$ towards the north celestial pole, $\vers{Q}$ towards the point where the meridian crosses the celestial equator above the horizon, and $\vers{W}$ towards the west point of the horizon, which lies on the equator at $H = 6\ \mathrm{h}$. Then

$$
\vers{s} = \cos\delta\cos H\,\vers{Q} + \cos\delta\sin H\,\vers{W} + \sin\delta\,\vers{P}.
$$

The zenith lies on the meridian at declination $\varphi$, so $\vers{Z} = \cos\varphi\,\vers{Q} + \sin\varphi\,\vers{P}$. The north point lies on the meridian $90^\circ$ from the zenith on the side of the pole, $\vers{N} = \cos\varphi\,\vers{P} - \sin\varphi\,\vers{Q}$, and the east point is $\vers{E} = -\vers{W}$. In the horizontal frame $\vers{s} = \cos a\cos A\,\vers{N} + \cos a\sin A\,\vers{E} + \sin a\,\vers{Z}$, so the three dot products give

$$
\begin{aligned}
\sin a &= \vers{s}\cdot\vers{Z} = \sin\varphi\sin\delta + \cos\varphi\cos\delta\cos H,\\
\cos a\cos A &= \vers{s}\cdot\vers{N} = \cos\varphi\sin\delta - \sin\varphi\cos\delta\cos H,\\
\cos a\sin A &= \vers{s}\cdot\vers{E} = -\cos\delta\sin H .
\end{aligned}
$$

The first line gives $a$ directly, since $-90^\circ \le a \le 90^\circ$. The azimuth needs both of the last two lines: $A = \operatorname{atan2}(\cos a\sin A,\ \cos a\cos A)$.

Exactly the same steps convert equatorial to galactic: the north galactic pole takes the place of the zenith, and

$$
\sin b = \sin\delta_\text{NGP}\sin\delta + \cos\delta_\text{NGP}\cos\delta\cos(\alpha - \alpha_\text{NGP}).
$$

The **angular separation** $\theta$ of two objects follows from the same idea: $\cos\theta = \vers{s}_1\cdot\vers{s}_2$, which in equatorial coordinates is

$$
\cos\theta = \sin\delta_1\sin\delta_2 + \cos\delta_1\cos\delta_2\cos(\alpha_1 - \alpha_2).
$$

For small separations this becomes $\theta \approx \sqrt{(\Delta\alpha\cos\delta)^2 + (\Delta\delta)^2}$.

![The observer's meridian seen edge-on for latitude $\varphi = 51.5^\circ$: the north celestial pole stands at altitude $\varphi$ above the north point, the celestial equator crosses the meridian at altitude $90^\circ - \varphi$ in the south, and Sirius, at declination $\delta = -16.7^\circ$, transits $|\delta|$ below the equator](../../../figures/astrophysics/observational-foundations/meridian-section.svg)

## Worked example: Sirius seen from London

Sirius has J2000 coordinates $\alpha = 6\ \mathrm{h}\,45\ \mathrm{min}\,08.9\ \mathrm{s}$, $\delta = -16^\circ\,42'\,58''$. In degrees, $\alpha = 15\times(6 + 45/60 + 8.9/3600) = 101.29^\circ$ and $\delta = -16.72^\circ$. Take an observer in London, $\varphi = 51.5^\circ$.

**Transit.** On the meridian $H = 0$ and $\sin a = \cos(\varphi - \delta)$, so $a = 90^\circ - \varphi + \delta = 90^\circ - 51.5^\circ - 16.72^\circ = 21.78^\circ$. Sirius never climbs higher than about $22^\circ$ from London; this happens when $\mathrm{LST} = 6\ \mathrm{h}\,45\ \mathrm{min}$.

**Two hours later**, $H = 2\ \mathrm{h} = 30^\circ$. With $\sin\varphi = 0.7826$, $\cos\varphi = 0.6225$, $\sin\delta = -0.2877$, $\cos\delta = 0.9577$:

$$
\sin a = 0.7826\times(-0.2877) + 0.6225\times0.9577\times0.8660 = -0.2251 + 0.5163 = 0.2912,
$$

so $a = 16.93^\circ$. For the azimuth,

$$
\cos a\cos A = 0.6225\times(-0.2877) - 0.7826\times0.9577\times0.8660 = -0.8282,\qquad
\cos a\sin A = -0.9577\times0.5 = -0.4789 .
$$

Both are negative, so $A$ lies between $180^\circ$ and $270^\circ$: $A = 180^\circ + \arctan(0.4789/0.8282) = 210.0^\circ$, a little west of south-south-west.

**Rising and setting.** Setting $a = 0$ in the altitude formula gives $\cos H_0 = -\tan\varphi\tan\delta = -1.257\times(-0.3004) = 0.3777$, so $H_0 = 67.8^\circ = 4\ \mathrm{h}\,31\ \mathrm{min}$. Sirius is above the geometric horizon for $2H_0 \approx 9\ \mathrm{h}$ of each sidereal day.

**Galactic latitude.** With $\alpha - \alpha_\text{NGP} = -91.57^\circ$,

$$
\sin b = 0.4560\times(-0.2877) + 0.8900\times0.9577\times(-0.0274) = -0.1312 - 0.0234 = -0.1545,
$$

so $b = -8.89^\circ$: Sirius lies just south of the plane of the Milky Way. The full conversion gives $l = 227.2^\circ$.

## Checks and limiting cases

- **Unit length.** Squaring and adding the three horizontal components must give $1$. Here $0.2912^2 + 0.8282^2 + 0.4789^2 = 0.0848 + 0.6859 + 0.2293 = 1.000$. This catches most sign and transcription errors.
- **Observer at the North Pole**, $\varphi = 90^\circ$: $\sin a = \sin\delta$, so altitude equals declination and every star circles parallel to the horizon, never rising or setting.
- **Observer on the equator**, $\varphi = 0$: $\sin a = \cos\delta\cos H$. Every star is above the horizon for $|H| < 6\ \mathrm{h}$, half of each sidereal day, and rises vertically.
- **The pole itself**, $\delta = 90^\circ$: $\sin a = \sin\varphi$, independent of $H$. Polaris lies within about a degree of the pole, so its altitude gives the observer's latitude to that accuracy, one of the oldest navigational uses of these ideas.
- **Circumpolar stars.** $\cos H_0 = -\tan\varphi\tan\delta$ has no solution when its right side is below $-1$, that is when $\delta > 90^\circ - \varphi$: the star never sets. From London that means $\delta > 38.5^\circ$; stars with $\delta < -38.5^\circ$ never rise.
- **Galactic definitions.** The north galactic pole put into the galactic formula gives $\sin b = 1$; the galactic centre ($\alpha = 266.40^\circ$, $\delta = -28.94^\circ$) gives $b = 0.00^\circ$, $l = 360.0^\circ \equiv 0^\circ$.

## Common mistakes

- **Hours used as degrees.** $\alpha = 6.75$ is $6.75\ \mathrm{h} = 101.25^\circ$, not $6.75^\circ$. A minute of right ascension ($15'$) is also fifteen times a minute of arc.
- **Right ascension differences are not distances on the sky.** Two stars at $\delta = 60^\circ$ that differ by $1\ \mathrm{h}$ in $\alpha$ are $7.48^\circ$ apart, not $15^\circ$: hour circles converge towards the poles, hence the $\cos\delta$ factor.
- **Opposite senses.** Right ascension grows eastward, hour angle westward. Mixing them flips east and west.
- **Azimuth conventions.** Some texts measure azimuth from south towards west; this page uses north through east. State which.
- **Quadrants.** $\arctan(y/x)$ cannot tell $30^\circ$ from $210^\circ$; use $\operatorname{atan2}$, as in the example.
- **Forgetting the epoch.** Earth's axis precesses, so the celestial poles and the equinox drift by about $50.3''$ per year, one turn in about $26\,000$ years. Equatorial and ecliptic coordinates are always given for an equinox, usually J2000.0; by 2026 the equinox has moved about $22'$.
- **Taking altitudes literally near the horizon.** These formulas are geometric. Atmospheric refraction lifts objects near the horizon by about half a degree, and for nearby bodies such as the Moon the observer's offset from Earth's centre (parallax) matters.

## Where this leads

Celestial coordinates tell us only *where* an object is on the sky, not how far away it is or how bright. The page on magnitudes builds on this one: a catalogue entry gives a star's $(\alpha, \delta)$ together with its brightness, and later pages on astronomical distances supply the third coordinate, the distance along $\vers{s}$. The mathematics is that of [vector components](../../geometry/vector-algebra/vector-components.md) and the [dot product](../../geometry/vector-algebra/dot-product.md); the daily turning of horizontal coordinates is the sky's view of Earth's rotation, treated in [rotating reference frames](../../mechanics/kinematics/rotating-reference-frames.md).
