import { useLayoutEffect, type RefObject } from 'react';
import { usePrefersReducedMotion } from './useMediaQuery';

// Follow the actual mouse (including a trackpad on a touch device). Retarget
// one frame loop instead of restarting a CSS transition on every pointer event.
function followMouse(room: HTMLElement) {
  let x = 0, y = 0, targetX = 0, targetY = 0;
  let frame = 0, last = 0;
  let pointer: PointerEvent | null = null;
  function draw(now: number) {
    // High-rate mice can deliver several positions per paint. Read the
    // stationary crop only once and before writing either style.
    if (pointer) {
      const rect = room.getBoundingClientRect();
      if (rect.width && rect.height) {
        targetX = 2 * (pointer.clientX - rect.left) / rect.width - 1;
        targetY = 2 * (pointer.clientY - rect.top) / rect.height - 1;
      }
      pointer = null;
    }
    const blend = 1 - Math.exp(-Math.max(0, now - last) / 55);
    last = now;
    const settled = Math.max(Math.abs(targetX - x), Math.abs(targetY - y)) < 0.002;
    x = settled ? targetX : x + (targetX - x) * blend;
    y = settled ? targetY : y + (targetY - y) * blend;
    room.style.setProperty('--room-look', x.toFixed(4));
    room.style.setProperty('--room-rise', y.toFixed(4));
    frame = settled ? 0 : requestAnimationFrame(draw);
  }
  function schedule() {
    if (!frame) {
      last = performance.now();
      frame = requestAnimationFrame(draw);
    }
  }
  function move(event: PointerEvent) {
    if (event.pointerType !== 'mouse') return;
    pointer = event;
    schedule();
  }
  function centre() {
    pointer = null;
    targetX = targetY = 0;
    if (x || y) schedule();
  }
  room.addEventListener('pointermove', move);
  room.addEventListener('pointerleave', centre);
  room.addEventListener('pointercancel', centre);
  return () => {
    cancelAnimationFrame(frame);
    room.removeEventListener('pointermove', move);
    room.removeEventListener('pointerleave', centre);
    room.removeEventListener('pointercancel', centre);
    room.style.removeProperty('--room-look');
    room.style.removeProperty('--room-rise');
  };
}

// Match exit-crossing 0% to 100% on engines without named view timelines.
// The TV picture is outside the header, so it needs the same progress.
function followScroll(room: HTMLElement) {
  const player = room.classList.contains('tv-header') ? document.querySelector<HTMLElement>('.tv-layer') : null;
  let frame = 0;
  let previous = -1;
  function measure() {
    frame = 0;
    const { top, height } = room.getBoundingClientRect();
    const progress = height ? Math.min(1, Math.max(0, -top / height)) : 0;
    if (progress === previous) return;
    previous = progress;
    room.style.setProperty('--room-exit', String(progress));
    player?.style.setProperty('--room-exit', String(progress));
  }
  function schedule() {
    if (!frame) frame = requestAnimationFrame(measure);
  }
  measure();
  const observer = new ResizeObserver(schedule);
  observer.observe(room);
  window.addEventListener('scroll', schedule, { passive: true });
  window.addEventListener('resize', schedule);
  return () => {
    cancelAnimationFrame(frame);
    observer.disconnect();
    window.removeEventListener('scroll', schedule);
    window.removeEventListener('resize', schedule);
    room.style.removeProperty('--room-exit');
    player?.style.removeProperty('--room-exit');
  };
}

export function useHeaderMotion(box: RefObject<HTMLElement | null>, enabled = true) {
  const reduced = usePrefersReducedMotion();
  const active = enabled && !reduced;
  useLayoutEffect(() => {
    const room = box.current;
    if (!active || !room) return;
    const stopMouse = followMouse(room);
    const native = getComputedStyle(room).getPropertyValue('view-timeline-name');
    const stopScroll = native && native !== 'none' ? undefined : followScroll(room);
    return () => {
      stopMouse();
      stopScroll?.();
    };
  }, [active, box]);
  return active ? { 'data-room-motion': '' } : undefined;
}
