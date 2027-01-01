export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

interface Arrangement {
  /** What everything needs at its smallest. More than there is means scrolling. */
  minHeight: number;
  /** The big ones first. */
  boxes: Box[];
}

const GAP = 14;
const SHAPE = 16 / 9;
/** Below this, the room is on a phone, where scrolling beats tiny pictures. */
const NARROW = 600;
const SMALL = 232;

/** Fits 16:9 pictures in the space, as large as they can be, with a row of small ones below. */
export function arrange(
  space: { width: number; height: number },
  big: number,
  small: number,
  limit = Infinity,
): Arrangement {
  const { width } = space;
  const columnsOf = (side: number) => Math.max(1, Math.floor((width + GAP) / (side + GAP)));
  const heightOf = (count: number, columns: number, side: number) => {
    const rows = Math.ceil(count / columns);
    return rows * (side / SHAPE + GAP) - GAP;
  };
  const smallSide = Math.floor(Math.min(SMALL, (width - GAP) / 2));
  const smallHeight = small ? heightOf(small, columnsOf(smallSide), smallSide) + GAP : 0;
  const least = Math.min(limit, width, width < NARROW ? width : big === 1 ? 480 : 280);
  const minHeight = Math.ceil(heightOf(big, columnsOf(least), least) + smallHeight);
  const height = Math.max(space.height, minHeight);

  let [side, columns] = [0, 1];
  for (let option = 1; option <= big; option++) {
    const rows = Math.ceil(big / option);
    const across = (width - GAP * (option - 1)) / option;
    const down = ((height - smallHeight - GAP * (rows - 1)) / rows) * SHAPE;
    const fits = Math.floor(Math.min(limit, across, down));
    if (fits > side) [side, columns] = [fits, option];
  }

  const bigHeight = heightOf(big, columns, side);
  const top = (height - bigHeight - smallHeight) / 2;
  const place = (count: number, columns: number, side: number, top: number): Box[] =>
    Array.from({ length: count }, (_, at) => {
      const row = Math.floor(at / columns);
      const inRow = Math.min(columns, count - row * columns);
      return {
        left: Math.round((width - inRow * (side + GAP) + GAP) / 2 + (at % columns) * (side + GAP)),
        top: Math.round(top + row * (side / SHAPE + GAP)),
        width: side,
        height: Math.round(side / SHAPE),
      };
    });
  return {
    minHeight,
    boxes: [
      ...place(big, columns, side, top),
      ...place(small, columnsOf(smallSide), smallSide, top + bigHeight + GAP),
    ],
  };
}
