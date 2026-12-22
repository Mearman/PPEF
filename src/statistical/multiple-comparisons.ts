/**
 * Multiple comparison correction.
 */

/**
 * Benjamini-Hochberg false discovery rate correction (Benjamini and Hochberg, 1995).
 *
 * @param pValues - p-values of one family of related comparisons
 * @param alpha - False discovery rate
 * @returns Adjusted p-values and rejection decisions, in the order of the input
 */
export const benjaminiHochberg = (
	pValues: readonly number[],
	alpha = 0.05,
): { adjusted: number[]; rejected: boolean[] } => {
	const count = pValues.length;
	const order = pValues.map((p, index) => ({ p, index })).sort((a, b) => a.p - b.p);
	const adjusted = new Array<number>(count);
	let running = 1;
	for (let rank = count; rank > 0; rank--) {
		const { p, index } = order[rank - 1];
		running = Math.min(running, (p * count) / rank);
		adjusted[index] = running;
	}
	return { adjusted, rejected: adjusted.map((p) => p <= alpha) };
};
