/**
 * Seeded pseudo-random number generator (xoshiro128**, state expanded from the seed by SplitMix32).
 *
 * The algorithm is part of the cross-language specification, so that every implementation draws the same resamples from the same seed.
 */

const rotateLeft = (value: number, bits: number): number =>
	((value << bits) | (value >>> (32 - bits))) >>> 0;

/**
 * Create a generator of unsigned 32-bit integers.
 *
 * @param seed - Integer seed, taken modulo 2^32
 * @returns A function returning the next integer in [0, 2^32)
 */
export const createRandom = (seed: number): (() => number) => {
	let mixerState = seed >>> 0;
	const mix = (): number => {
		mixerState = (mixerState + 0x9e3779b9) >>> 0;
		let z = mixerState;
		z = Math.imul(z ^ (z >>> 16), 0x21f0aaad);
		z = Math.imul(z ^ (z >>> 15), 0x735a2d97);
		return (z ^ (z >>> 15)) >>> 0;
	};

	let s0 = mix();
	let s1 = mix();
	let s2 = mix();
	let s3 = mix();

	return () => {
		const result = Math.imul(rotateLeft(Math.imul(s1, 5) >>> 0, 7), 9) >>> 0;
		const t = (s1 << 9) >>> 0;
		s2 = (s2 ^ s0) >>> 0;
		s3 = (s3 ^ s1) >>> 0;
		s1 = (s1 ^ s2) >>> 0;
		s0 = (s0 ^ s3) >>> 0;
		s2 = (s2 ^ t) >>> 0;
		s3 = rotateLeft(s3, 11);
		return result;
	};
};
