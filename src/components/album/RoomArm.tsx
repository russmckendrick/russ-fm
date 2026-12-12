import { useEffect, useRef, useState } from 'react';
import { usePrefersReducedMotion } from '@/hooks/useMediaQuery';
import type { ArmPose, ArmRegion, Tonearm } from '@/lib/tonearm';
import type { ReleaseRoom } from '@/lib/releaseRooms';

interface RoomArmProps {
  room: ReleaseRoom;
  /** The room photo's box, in the container's px. */
  img: { left: number; top: number; width: number; height: number };
  /** Down on the record, or parked on its rest. */
  down: boolean;
  /** Called once the arm has finished moving to `down`. */
  onSettled?: (down: boolean) => void;
  /** The record is spinning at 45 (scrobbling): the warp comes round faster. */
  fast?: boolean;
  /** Park in about half the time: someone asked for the next record and is waiting. */
  quick?: boolean;
}

// Timings of the cue and the swing, ms.
const LIFT_MS = 380;
const SWING_MS = 950;
const LOWER_MS = 650;
/** How long the arm takes to lift, swing and settle (to park, or to play after the cue's delay). */
export const ARM_MOVE_MS = LIFT_MS + SWING_MS + LOWER_MS;
/** A quick park's share of that. */
const QUICK = 0.5;
/** Before it cues in: lets a room or a record crossfade in first. */
const CUE_DELAY_MS = 500;

/** One turn of the room record (`.room-vinyl .spin-33` / `.spin-45` in player.css). */
const TURN_MS = 6000;
const TURN_FAST_MS = 1200;
/** How far a gentle warp lifts the playing arm, as a fraction of a full cue lift. */
const WARP_LIFT = 0.05;
/** The entire warp is only 1–2 px at the stylus. Skip imperceptible changes. */
const WARP_STEP = WARP_LIFT / 12;

/** The warp's lift at a point in the turn (0–1): one swell a turn and a smaller ripple, never below the record. */
const warp = (turn: number) => {
  const a = Math.PI * 2 * turn;
  return WARP_LIFT * (0.5 - 0.5 * Math.cos(a)) * (0.8 + 0.2 * Math.sin(2 * a + 0.7));
};

const easeInOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);
/** The cue lowering: quick, then a soft settle. */
const easeSettle = (t: number) => 1 - Math.pow(1 - t, 3) * Math.cos(t * 2.2);

/**
 * The release room's tonearm, in 3D over a photo that has only the arm's base
 * (rooms with `arm` in src/config/release-rooms.json). Moving between down and
 * parked, it lifts on the cue, swings, and lowers. It draws only while moving,
 * and loads three.js on first use. Every room's arm is drawn by one shared
 * renderer (src/lib/tonearm.ts) and copied onto this 2D canvas, so a new room
 * costs no new WebGL context or shaders. Without WebGL it draws nothing.
 */
export function RoomArm({ room, img, down, onSettled, fast = false, quick = false }: RoomArmProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [arm, setArm] = useState<Tonearm | null>(null);
  const pose = useRef<ArmPose | null>(null);
  const settled = useRef(onSettled);
  settled.current = onSettled;
  const hurry = useRef(quick);
  hurry.current = quick;
  const [playing, setPlaying] = useState(false);
  const [visible, setVisible] = useState(false);
  const reduced = usePrefersReducedMotion();

  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    let live = true;
    let started = false;
    let made: Tonearm | null = null;
    // On narrow screens the crop can exclude the entire deck. Don't load
    // three.js until the arm enters view. Keep the compiled arm for re-entry.
    const observer = new IntersectionObserver(([entry]) => {
      setVisible(entry.isIntersecting);
      if (!entry.isIntersecting || started) return;
      started = true;
      import('@/lib/tonearm')
        .then(({ createTonearm }) => (live ? createTonearm(el, room) : null))
        .then(arm => {
          if (!arm) return;
          if (!live) return arm.dispose();
          made = arm;
          setArm(arm);
        })
        .catch(() => {});
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
      live = false;
      made?.dispose();
    };
  }, [room]);

  // The canvas follows the photo's size.
  const width = arm ? (arm.region.width / 100) * img.width : 0;
  useEffect(() => {
    if (arm && width > 0) arm.resize(width);
  }, [arm, width]);

  // Move to down / parked.
  useEffect(() => {
    setPlaying(false);
    if (!visible || !arm) {
      // A hidden deck must never hold up a record change.
      if (!down) settled.current?.(false);
      if (arm) pose.current = down ? arm.play : arm.rest;
      return;
    }
    const from = pose.current ?? arm.rest;
    const goal = down ? arm.play : arm.rest;
    if (reduced || (from.yaw === goal.yaw && Math.abs(from.lift - goal.lift) <= WARP_LIFT)) {
      pose.current = goal;
      arm.draw(goal);
      settled.current?.(down);
      setPlaying(down && !reduced);
      return;
    }
    // Lift, swing, lower; each from wherever the last move left the arm.
    const k = !down && hurry.current ? QUICK : 1;
    const steps: { ms: number; to: Partial<ArmPose>; ease?: (t: number) => number }[] = [
      { ms: LIFT_MS * k, to: { lift: 1 } },
      { ms: SWING_MS * k, to: { yaw: goal.yaw } },
      { ms: LOWER_MS * k, to: { lift: goal.lift }, ease: easeSettle },
    ];
    let frame = 0;
    let step = 0;
    let start = performance.now();
    let at = { ...from };
    const tick = (now: number) => {
      const s = steps[step];
      const t = Math.min(1, (now - start) / s.ms);
      const e = (s.ease ?? easeInOut)(t);
      const p = {
        yaw: s.to.yaw === undefined ? at.yaw : at.yaw + (s.to.yaw - at.yaw) * e,
        lift: s.to.lift === undefined ? at.lift : at.lift + (s.to.lift - at.lift) * e,
      };
      pose.current = p;
      arm.draw(p);
      if (t < 1) {
        frame = requestAnimationFrame(tick);
      } else if (++step < steps.length) {
        at = { ...p };
        start = now;
        frame = requestAnimationFrame(tick);
      } else {
        settled.current?.(down);
        setPlaying(down);
      }
    };
    // The canvas already shows the resting pose during the cue delay.
    const delay = window.setTimeout(() => {
      start = performance.now();
      frame = requestAnimationFrame(tick);
    }, down ? CUE_DELAY_MS : 0);
    return () => {
      window.clearTimeout(delay);
      cancelAnimationFrame(frame);
    };
  }, [arm, down, visible, reduced]);

  // Down on a spinning record, the arm rides its slight warp: a faint rise and fall once a turn.
  useEffect(() => {
    if (!arm || !playing || !visible || reduced) return;
    const turnMs = fast ? TURN_FAST_MS : TURN_MS;
    const start = performance.now();
    const timer = window.setInterval(() => {
      if (document.hidden) return;
      const lift = arm.play.lift + warp(((performance.now() - start) / turnMs) % 1);
      if (Math.abs(lift - (pose.current?.lift ?? 0)) < WARP_STEP) return;
      const p = { yaw: arm.play.yaw, lift };
      pose.current = p;
      arm.draw(p);
    }, turnMs / 60);
    return () => window.clearInterval(timer);
  }, [arm, playing, fast, visible, reduced]);

  // Before the model loads, observe its side of the platter. The left
  // boundary matches the orthographic camera in tonearm.ts.
  const left = room.record.x - room.record.rx * 0.35;
  const r: ArmRegion = arm?.region ?? { left, top: 0, width: 100 - left, height: 100 };
  return (
    <canvas
      ref={canvas}
      aria-hidden
      className="release-room-arm"
      style={{
        left: img.left + (r.left / 100) * img.width,
        top: img.top + (r.top / 100) * img.height,
        width: (r.width / 100) * img.width,
        height: (r.height / 100) * img.height,
      }}
    />
  );
}
