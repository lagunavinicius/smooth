//! Springs that can be interrupted at any moment without a jump, and the motion
//! tokens the shell is built from. No OS code.

use std::time::{Duration, Instant};

/// A mass-1 spring. `omega` is the undamped angular frequency in rad/s, `zeta` the damping ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub const fn new(omega: f32, zeta: f32) -> Self {
        Self { omega, zeta }
    }

    /// What Windows calls the period of a spring animation. Despite the name it is not the time of
    /// one oscillation but the inverse of the angular frequency (measured, not documented).
    pub fn period(&self) -> Duration {
        Duration::from_secs_f32(1.0 / self.omega)
    }

    /// Position and velocity `t` seconds after starting at `x0` with velocity `v0`.
    pub fn sample(&self, x0: f32, v0: f32, target: f32, t: f32) -> (f32, f32) {
        let (w, z, d) = (self.omega, self.zeta, x0 - target);
        if t <= 0.0 {
            return (x0, v0);
        }
        if (z - 1.0).abs() < 1e-3 {
            let c = v0 + w * d;
            let e = (-w * t).exp();
            return (target + (d + c * t) * e, (c - w * (d + c * t)) * e);
        }
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * t).exp();
            let b = (v0 + z * w * d) / wd;
            let (s, c) = (wd * t).sin_cos();
            let x = e * (d * c + b * s);
            let v = -z * w * x + e * wd * (b * c - d * s);
            return (target + x, v);
        }
        let q = w * (z * z - 1.0).sqrt();
        let (r1, r2) = (-z * w + q, -z * w - q);
        let c2 = (v0 - r1 * d) / (r2 - r1);
        let c1 = d - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (target + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    }

    /// Time until the envelope is within `eps` of the travelled distance.
    pub fn settle(&self, eps: f32) -> f32 {
        let decay = if self.zeta <= 1.0 { self.zeta * self.omega } else { self.omega * (self.zeta - (self.zeta * self.zeta - 1.0).sqrt()) };
        -eps.ln() / decay
    }

    pub fn overshoot(&self) -> f32 {
        if self.zeta >= 1.0 {
            0.0
        } else {
            (-self.zeta * std::f32::consts::PI / (1.0 - self.zeta * self.zeta).sqrt()).exp()
        }
    }
}

/// A value on a spring. Mirrors what the compositor runs, so a new target can start
/// from the exact position and velocity on screen.
#[derive(Clone, Copy, Debug)]
pub struct Animated {
    pub spring: Spring,
    from: f32,
    velocity: f32,
    target: f32,
    start: Instant,
    instant: bool,
}

impl Animated {
    pub fn new(value: f32) -> Self {
        Self { spring: Spring::new(15.0, 1.0), from: value, velocity: 0.0, target: value, start: Instant::now(), instant: true }
    }
    pub fn target(&self) -> f32 {
        self.target
    }
    pub fn at(&self, now: Instant) -> (f32, f32) {
        if self.instant {
            return (self.target, 0.0);
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        if t > self.spring.settle(0.0005) {
            return (self.target, 0.0);
        }
        self.spring.sample(self.from, self.velocity, self.target, t)
    }
    pub fn value(&self, now: Instant) -> f32 {
        self.at(now).0
    }
    /// How long until it is within `eps` of its target and stays there.
    pub fn left(&self, now: Instant, eps: f32) -> Duration {
        if self.settled(now) {
            return Duration::ZERO;
        }
        let gone = now.saturating_duration_since(self.start).as_secs_f32();
        const STEP: f32 = 0.004;
        let steps = ((self.spring.settle(0.0005) - gone) / STEP).max(0.0) as u32;
        let far = |i: &u32| (self.spring.sample(self.from, self.velocity, self.target, gone + *i as f32 * STEP).0 - self.target).abs() > eps;
        (0..=steps).rev().find(far).map_or(Duration::ZERO, |i| Duration::from_secs_f32((i + 1) as f32 * STEP))
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.instant || now.saturating_duration_since(self.start).as_secs_f32() > self.spring.settle(0.0005)
    }
    pub fn set(&mut self, value: f32) {
        *self = Self { target: value, from: value, velocity: 0.0, instant: true, ..*self };
    }
    /// Be there now, on the way at that speed.
    pub fn catch(&mut self, now: Instant, value: f32, velocity: f32) {
        *self = Self { from: value, velocity, target: value, start: now, instant: false, ..*self };
    }
    /// Head for `target`, keeping position and velocity. Returns the starting velocity.
    pub fn go(&mut self, now: Instant, target: f32, spring: Option<Spring>) -> f32 {
        let Some(spring) = spring else {
            self.set(target);
            return 0.0;
        };
        let (x, v) = self.at(now);
        *self = Self { spring, from: x, velocity: v, target, start: now, instant: (x - target).abs() < 1e-4 && v.abs() < 1e-3 };
        v
    }
}

/// How much of two things that take each other's place is there: 1 is all of the first, 0 all of the second. Knows where it is at
/// any moment, so it can be told to turn round halfway.
#[derive(Clone, Debug)]
pub struct Fade {
    start: Instant,
    /// Seconds from the start, and the value there. In between it is a straight line.
    path: Vec<(f32, f32)>,
}
impl Fade {
    pub fn new(first: bool) -> Self {
        Self { start: Instant::now(), path: vec![(0.0, first as u8 as f32)] }
    }
    pub fn target(&self) -> bool {
        self.path[self.path.len() - 1].1 > 0.5
    }
    pub fn value(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        match self.path.iter().position(|p| p.0 > t) {
            Some(0) => self.path[0].1,
            Some(n) => {
                let ((a, x), (b, y)) = (self.path[n - 1], self.path[n]);
                x + (y - x) * (t - a) / (b - a)
            }
            None => self.path[self.path.len() - 1].1,
        }
    }
    pub fn settled(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start).as_secs_f32() >= self.path[self.path.len() - 1].0
    }
    /// Go to the first or to the second, from where it is. All of the way takes `time`. The second only takes over after `wait`,
    /// when the first has come to its place. If there is time for that, the first is whole until then; otherwise it turns round
    /// at once. Returns the way.
    pub fn go(&mut self, now: Instant, first: bool, wait: Duration, time: Duration) -> &[(f32, f32)] {
        let (from, wait, time) = (self.value(now), wait.as_secs_f32(), time.as_secs_f32());
        let whole = (1.0 - from) * time;
        self.path = vec![(0.0, from)];
        if first {
            self.path.push((whole, 1.0));
        } else if wait > whole {
            self.path.extend([(whole, 1.0), (wait, 1.0), (wait + time, 0.0)]);
        } else {
            self.path.push((from * time, 0.0));
        }
        self.start = now;
        &self.path
    }
    /// How much can be seen of the first and of the second. Never all of both, and never little of both.
    pub fn both(value: f32) -> (f32, f32) {
        ((value * FULL).min(1.0), ((1.0 - value) * FULL).min(1.0))
    }
}
/// Each is whole before the other has gone.
pub const FULL: f32 = 1.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Springy,
    Calm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Speed {
    Relaxed,
    #[default]
    Normal,
    Snappy,
}

/// Every duration and spring in the shell comes from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Motion {
    pub style: Style,
    pub speed: Speed,
    /// No animations are wanted: everything arrives at once.
    pub reduced: bool,
}

impl Motion {
    fn k(&self) -> f32 {
        match self.speed {
            Speed::Relaxed => 0.72,
            Speed::Normal => 1.0,
            Speed::Snappy => 1.4,
        }
    }
    fn spring(&self, omega: f32, zeta: f32) -> Option<Spring> {
        if self.reduced {
            return None;
        }
        let zeta = if self.style == Style::Calm { 1.0 } else { zeta };
        Some(Spring::new(omega * self.k(), zeta))
    }
    fn time(&self, ms: f32) -> Duration {
        if self.reduced {
            Duration::ZERO
        } else {
            Duration::from_secs_f32(ms / 1000.0 / self.k())
        }
    }
    /// The pill growing into a panel, an island opening.
    pub fn panel(&self) -> Option<Spring> {
        self.spring(15.0, 0.78)
    }
    /// Shrinking back never overshoots: a bounce on the way out reads as a glitch.
    pub fn retreat(&self) -> Option<Spring> {
        self.spring(19.0, 1.0)
    }
    /// Selection rings, dragged things finding their place, icon magnification.
    pub fn follow(&self) -> Option<Spring> {
        self.spring(22.0, 0.82)
    }
    /// One line of a song giving way to the next: slow enough to be seen, done long before the one after it.
    pub fn verse(&self) -> (Option<Spring>, Duration) {
        (self.spring(11.0, 0.85), self.time(240.0))
    }
    pub fn content_in(&self) -> Duration {
        self.time(150.0)
    }
    pub fn content_out(&self) -> Duration {
        self.time(80.0)
    }
    /// One shape taking the place of another that looks the same there.
    pub fn swap(&self) -> Duration {
        self.time(80.0)
    }
    pub fn popover(&self) -> Duration {
        self.time(140.0)
    }
    /// Coming over the edge of the screen. `near` is 1 at the pointer and falls to 0 far from it:
    /// what is close swings the most, so the bar looks fullest where the pointer is.
    pub fn emerge(&self, near: f32) -> Option<Spring> {
        self.spring(23.0 + 4.0 * near, 0.78 - 0.24 * near)
    }
    /// Going back over it.
    pub fn sink(&self) -> Option<Spring> {
        self.spring(18.0, 1.0)
    }
    /// The run-up before that: how fast it sets out the other way, as a part of the whole way each second. With the spring it
    /// gets faster, so it goes equally far back at any speed. What is close to the pointer goes further, and nothing where
    /// it is to be calm.
    pub fn run_up(&self, near: f32) -> Option<f32> {
        self.sink().filter(|_| self.style != Style::Calm).map(|s| s.omega * (0.36 + 0.22 * near))
    }
    /// How long that can be seen.
    pub fn sinking(&self) -> Duration {
        self.time(260.0)
    }
    /// When the wave that starts at the pointer gets `far` away from it.
    pub fn wave(&self, far: f32) -> Duration {
        self.time((far / 8.0).clamp(0.0, 120.0))
    }
    /// Something small that was let go, or has just appeared.
    pub fn bounce(&self) -> Option<Spring> {
        self.spring(25.0, 0.42)
    }
    /// What hangs on the pointer swings back.
    pub fn swing(&self) -> Option<Spring> {
        self.spring(13.0, 0.5)
    }
    /// One hop of an icon, from the ground to the ground.
    pub fn hop(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(520.0)
        }
    }
    /// Light spreading from a click.
    pub fn bloom(&self) -> Duration {
        self.time(420.0)
    }
    /// A picture on its way across the screen; not at all for those who like it calm.
    pub fn flight(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(560.0)
        }
    }
    /// Hover and press feedback drawn by the app itself.
    pub fn feedback(&self) -> Option<Spring> {
        self.spring(32.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Duration = Duration::from_millis(80);
    fn after(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }
    #[test]
    fn what_is_caught_goes_on_like_the_one_it_was_taken_from() {
        let (t, s) = (Instant::now(), Some(Spring::new(19.0, 1.0)));
        let mut a = Animated::new(0.0);
        a.go(t, 100.0, s);
        a.go(after(t, 60), 10.0, s);
        // Half as large and somewhere else, taken over on the way.
        let (x, v) = a.at(after(t, 90));
        let mut b = Animated::new(-3.0);
        b.catch(after(t, 90), x / 2.0 + 7.0, v / 2.0);
        b.go(after(t, 90), 12.0, s);
        for ms in [90, 120, 200, 400, 2000] {
            assert!((a.value(after(t, ms)) / 2.0 + 7.0 - b.value(after(t, ms))).abs() < 0.1, "{ms}");
        }
    }
    #[test]
    fn two_shapes_are_never_both_whole_and_never_both_gone() {
        for i in 0..=100 {
            let (a, b) = Fade::both(i as f32 / 100.0);
            assert!(a < 1.0 || b < 1.0);
            assert!(1.0 - (1.0 - a) * (1.0 - b) > 0.95, "{i}: {a} {b}");
        }
        assert_eq!((Fade::both(1.0), Fade::both(0.0)), ((1.0, 0.0), (0.0, 1.0)));
    }
    #[test]
    fn the_second_waits_until_the_first_has_arrived() {
        let t = Instant::now();
        let mut f = Fade::new(false);
        f.go(t, true, Duration::ZERO, T);
        assert!((f.value(after(t, 40)) - 0.5).abs() < 0.01 && f.value(after(t, 80)) == 1.0 && f.settled(after(t, 80)));
        f.go(after(t, 500), false, Duration::from_millis(200), T);
        assert!(!f.target());
        assert_eq!((f.value(after(t, 500)), f.value(after(t, 699)), f.value(after(t, 781))), (1.0, 1.0, 0.0));
        assert!((f.value(after(t, 740)) - 0.5).abs() < 0.02 && !f.settled(after(t, 740)));
    }
    #[test]
    fn a_swap_turns_round_from_where_it_is() {
        let t = Instant::now();
        for (at, wait) in [(0, 0), (20, 0), (20, 10), (40, 30), (40, 150), (79, 0), (79, 200)] {
            let mut f = Fade::new(false);
            f.go(t, true, Duration::ZERO, T);
            let there = f.value(after(t, at));
            f.go(after(t, at), false, Duration::from_millis(wait), T);
            assert!((f.value(after(t, at)) - there).abs() < 1e-3, "a jump at {at}");
            // Without a jump on the way either: no more than the whole way in its time.
            let v: Vec<_> = (0..400).map(|i| f.value(after(t, at + i))).collect();
            assert!(v.windows(2).all(|p| (p[0] - p[1]).abs() < 0.02), "{at} {wait}");
            assert_eq!(v[399], 0.0);
            // With time enough the first is whole again before it goes.
            let top = v.iter().copied().fold(0.0, f32::max);
            assert_eq!(top == 1.0, wait as f32 > (1.0 - there) * 80.0, "{at} {wait} {top}");
        }
        // And the other way round.
        let mut f = Fade::new(true);
        f.go(t, false, Duration::from_millis(100), T);
        f.go(after(t, 50), true, Duration::ZERO, T);
        assert!((0..200).all(|i| f.value(after(t, 50 + i)) == 1.0), "it had not begun");
        f.go(after(t, 300), false, Duration::ZERO, T);
        f.go(after(t, 340), true, Duration::ZERO, T);
        assert!((f.value(after(t, 340)) - 0.5).abs() < 0.01 && f.value(after(t, 381)) == 1.0);
    }
    #[test]
    fn without_animations_one_shape_simply_follows_the_other() {
        let t = Instant::now();
        let mut f = Fade::new(false);
        assert_eq!(Motion { reduced: true, ..Motion::default() }.swap(), Duration::ZERO);
        f.go(t, true, Duration::ZERO, Duration::ZERO);
        assert!(f.value(t) == 1.0 && f.settled(t));
        f.go(t, false, Duration::ZERO, Duration::ZERO);
        assert!(f.value(t) == 0.0 && f.settled(t));
    }
    #[test]
    fn arrives_and_overshoots_as_configured() {
        let s = Spring::new(15.0, 0.7);
        let peak = (0..2000).map(|i| s.sample(0.0, 0.0, 1.0, i as f32 / 1000.0).0).fold(0.0, f32::max);
        assert!((peak - 1.0 - s.overshoot()).abs() < 1e-3);
        assert!((s.sample(0.0, 0.0, 1.0, 3.0).0 - 1.0).abs() < 1e-4);
    }

    #[test]
    fn leaving_can_be_seen() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Default::default() };
            let gone = |part: f32| m.sink().unwrap().sample(0.0, 0.0, 1.0, m.sinking().as_secs_f32() * part).0;
            assert!(gone(0.2) < 0.4 && gone(1.0) > 0.9, "{speed:?}: {} {}", gone(0.2), gone(1.0));
        }
    }

    #[test]
    fn the_bar_lifts_a_little_and_leaves_as_soon_as_before() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Default::default() };
            for (near, height) in [(0.0, 2.0..4.0), (1.0, 5.0..8.0)] {
                let at = |part| m.sink().unwrap().sample(0.0, -76.0 * m.run_up(near).unwrap(), 76.0, m.sinking().as_secs_f32() * part);
                assert!(height.contains(&-at(0.08).0), "{:?}", at(0.08));
                assert!(at(0.25).1 > 0.0, "on its way after a quarter of the time");
                assert!((0.9..=1.0).contains(&(at(1.0).0 / 76.0)));
            }
        }
        for m in [Motion { reduced: true, ..Default::default() }, Motion { style: Style::Calm, ..Default::default() }] {
            assert_eq!(m.run_up(1.0), None);
        }
    }
    #[test]
    fn it_is_there_when_it_says_so() {
        let t0 = Instant::now();
        for z in [0.5, 0.78, 1.0, 1.6] {
            let mut a = Animated::new(0.0);
            assert_eq!(a.left(t0, 1.0), Duration::ZERO);
            a.go(t0, 300.0, Some(Spring::new(21.0, z)));
            let there = a.left(t0, 1.0);
            assert!((a.value(t0 + there - Duration::from_millis(4)) - 300.0).abs() > 1.0, "{z}: not sooner");
            for ms in (0..1000).step_by(5) {
                assert!((a.value(t0 + there + Duration::from_millis(ms)) - 300.0).abs() <= 1.0, "{z}: and it stays");
            }
            let later = a.left(t0 + there / 2, 1.0);
            assert!(later.abs_diff(there / 2) <= Duration::from_millis(5), "{z}: {later:?} of {there:?}");
        }
    }
    #[test]
    fn velocity_is_the_derivative() {
        for z in [0.5, 0.8, 1.0, 1.6] {
            let s = Spring::new(12.0, z);
            let h = 1e-3;
            for t in [0.05f32, 0.2, 0.5] {
                let d = (s.sample(3.0, -4.0, 8.0, t + h).0 - s.sample(3.0, -4.0, 8.0, t - h).0) / (2.0 * h);
                assert!((d - s.sample(3.0, -4.0, 8.0, t).1).abs() < 0.05, "zeta {z} t {t}");
            }
        }
    }

    #[test]
    fn interrupting_does_not_jump() {
        let t0 = Instant::now();
        let mut a = Animated::new(0.0);
        a.go(t0, 100.0, Some(Spring::new(15.0, 0.75)));
        let mid = t0 + Duration::from_millis(90);
        let (x, v) = a.at(mid);
        a.go(mid, 20.0, Some(Spring::new(19.0, 1.0)));
        let (x2, v2) = a.at(mid);
        assert!((x - x2).abs() < 1e-3 && (v - v2).abs() < 1e-2 && v > 0.0);
    }

    #[test]
    fn reduced_motion_is_instant() {
        let m = Motion { reduced: true, ..Default::default() };
        assert!(m.panel().is_none() && m.content_in().is_zero());
        let mut a = Animated::new(0.0);
        a.go(Instant::now(), 5.0, m.panel());
        assert_eq!(a.value(Instant::now()), 5.0);
    }

    #[test]
    fn the_wave_starts_at_the_pointer() {
        let m = Motion::default();
        assert!(m.wave(0.0).is_zero() && m.wave(-5.0).is_zero());
        assert!(m.wave(100.0) < m.wave(300.0) && m.wave(1e6) <= Duration::from_millis(121));
        assert!(m.emerge(1.0).unwrap().overshoot() > m.emerge(0.0).unwrap().overshoot());
    }

    #[test]
    fn calm_never_overshoots() {
        let m = Motion { style: Style::Calm, ..Default::default() };
        assert_eq!(m.panel().unwrap().overshoot(), 0.0);
        assert_eq!(m.emerge(1.0).unwrap().overshoot(), 0.0);
        assert!(m.hop().is_zero());
    }
}
