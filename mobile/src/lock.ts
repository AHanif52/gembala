/// TECH 85.2, pen A325: the app asks for the phone's own lock after a while in the background
export const AFTER = [0, 1, 5, 15];
/// `away` = when the app left the screen (ms, 0 = it did not); a clock set back counts as too long
export const due = (away: number, mins: number, now: number) => mins > 0 && away > 0 && (now < away || now - away >= mins * 60_000);
