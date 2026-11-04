import { useCallback, useEffect, useRef, useState } from "react";

/** A replay plays the whole session in about this long, and never slower than real time. */
export const REPLAY_MS = 60_000;

/**
 * The playhead shared by the graph and the timeline. `head` is the newest
 * moment there is (the log's end, or now while it's live); `t` is the moment
 * drawn. While `follow` is on, `t` is `head`. Scrubbing, pausing or selecting
 * turns `follow` off; playing past `head` turns it back on.
 */
export function usePlayback(start: number, head: number) {
  const [follow, setFollow] = useState(true);
  const [playing, setPlaying] = useState(false);
  const [at, setAt] = useState(head);
  const t = follow ? head : Math.min(Math.max(at, start), head);
  const speed = Math.max(1, (head - start) / REPLAY_MS);

  // Read by the animation loop without restarting it.
  const latest = useRef({ head, speed });
  const position = useRef(at);
  useEffect(() => {
    latest.current = { head, speed };
  }, [head, speed]);

  useEffect(() => {
    if (!playing) return;
    let frame = 0;
    let last = performance.now();
    const step = (now: number) => {
      const dt = now - last;
      last = now;
      const { head, speed } = latest.current;
      position.current = Math.min(position.current + dt * speed, head);
      setAt(position.current);
      if (position.current >= head) {
        setPlaying(false);
        setFollow(true);
        return;
      }
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [playing]);

  const seek = useCallback((to: number) => {
    setFollow(false);
    setPlaying(false);
    setAt(to);
  }, []);

  /** Stops following (on selecting something) without moving the playhead. */
  const hold = useCallback(() => {
    setAt(t);
    setFollow(false);
  }, [t]);

  const toggle = useCallback(() => {
    if (playing) {
      setPlaying(false);
      setAt(t);
      setFollow(false);
      return;
    }
    // From the start when there's nothing left to play.
    position.current = t >= head ? start : t;
    setAt(position.current);
    setFollow(false);
    setPlaying(true);
  }, [playing, t, head, start]);

  const goLive = useCallback(() => {
    setPlaying(false);
    setFollow(true);
  }, []);

  return { t, follow, playing, speed, seek, hold, toggle, goLive };
}
