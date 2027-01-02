# sw_burst_maths

The mathematics of bursts (TL-388): plain numbers in, plain numbers out.

- `measure`: one burst of even samples. Its peak, its sum of squares, its ring, its shape in eight parts, and its decay: an
  exponential `a·exp(-t/tau)`, or two of them, fitted to the envelope after the peak. A burst that does not decay has a
  reason (`NoDecay`) in the place of a number.
- `group`: many bursts by chosen features. The number of groups is given or proposed. Each burst gets its group and its
  distance to it; a burst that belongs to none gets neither.

Times are in samples and a frequency is in periods a sample: who calls knows the rate.

## How a decay is fitted

1. The level and the noise come from the quiet samples before the burst. Without them the level is the one that the burst falls to: the
   mean of a ring over whole periods, or the constant of `a·exp(-t/tau) + level` fitted to a pulse, when it is clearly not
   0. Its error adds to that of tau. The noise under a ring is then taken as 0.
2. The peak is the first sample as high as the largest within the noise. The samples after it go through an FFT. A ring is there when a narrow line of at least three periods holds half of
   the energy.
3. The envelope is the RMS of blocks: whole half periods of the ring, or 64 equal parts of a pulse.
4. Levenberg-Marquardt fits `sqrt((a·exp(-t/tau))² + noise²)` to it. The error of tau comes from the residuals.
5. A fit that explains less than 90 % counts only where what it leaves looks like noise. A tone that stops has no decay.
6. A second exponential stays only where it makes the residuals clearly smaller and all four numbers stand above three times
   their errors.

## How groups are made

1. Sizes (length, peak, energy, tau, frequency, spacing) are compared as ratios, by their logarithm; the parts of a shape as they are.
   Each feature is divided by its spread; one that falls into two bunches by the spread inside them, so it counts more.
2. Ward's hierarchy joins the two closest again and again. Small side branches are left out of it.
3. The number of groups is the one asked for, or the greatest at which every two groups lie clearly apart.
4. Each burst goes to the nearest group, in units of the spread of that group, when it is within reach. Group 1 has the most.

Layer `foundation`, no dependencies on the workspace, `no_std`. All is in a fixed order and through `libm`.
