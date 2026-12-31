// The game that everyone is watching. All of it is drawn on a 640 by 360 area.

export const Scenery = () => (
  <>
    <rect x="0" y="0" width="640" height="360" fill="#1F2E52" />
    <rect x="40" y="60" width="54" height="230" fill="#2A3E6B" />
    <rect x="150" y="30" width="54" height="260" fill="#2A3E6B" />
    <rect x="300" y="80" width="54" height="210" fill="#2A3E6B" />
    <rect x="410" y="40" width="54" height="250" fill="#2A3E6B" />
    <rect x="560" y="70" width="54" height="220" fill="#2A3E6B" />
    <rect x="0" y="0" width="640" height="14" fill="#33507F" />
    <rect x="60" y="14" width="40" height="12" fill="#33507F" />
    <rect x="230" y="14" width="70" height="16" fill="#33507F" />
    <rect x="480" y="14" width="90" height="12" fill="#33507F" />
    <rect x="0" y="284" width="352" height="76" fill="#35577A" />
    <rect x="436" y="284" width="204" height="76" fill="#35577A" />
    <rect x="0" y="284" width="352" height="12" fill="#4FB477" />
    <rect x="436" y="284" width="204" height="12" fill="#4FB477" />
    <rect x="24" y="312" width="34" height="14" fill="#2B4766" />
    <rect x="120" y="330" width="44" height="14" fill="#2B4766" />
    <rect x="238" y="314" width="34" height="14" fill="#2B4766" />
    <rect x="480" y="322" width="44" height="14" fill="#2B4766" />
    <rect x="574" y="310" width="34" height="14" fill="#2B4766" />
    <rect x="352" y="344" width="84" height="16" fill="#17223E" />
    <path d="M352 344 L362 320 L373 344 L384 320 L394 344 L405 320 L415 344 L426 320 L436 344 Z" fill="#C9D3E6" />
    <rect x="56" y="186" width="150" height="22" fill="#35577A" />
    <rect x="56" y="186" width="150" height="10" fill="#4FB477" />
    <rect x="468" y="176" width="142" height="22" fill="#35577A" />
    <rect x="468" y="176" width="142" height="10" fill="#4FB477" />
    <rect x="524" y="112" width="46" height="64" fill="#17223E" />
    <rect x="530" y="118" width="34" height="58" fill="#7FE0B4" />
    <rect x="538" y="126" width="18" height="50" fill="#D8FFEE" />
    <rect x="250" y="134" width="6" height="24" fill="#6B4A2E" />
    <rect x="244" y="112" width="18" height="22" fill="#FF9A3D" />
    <rect x="248" y="118" width="10" height="16" fill="#FFD978" />
    <rect x="250" y="104" width="6" height="10" fill="#FF9A3D" />
    <rect x="500" y="122" width="6" height="24" fill="#6B4A2E" />
    <rect x="494" y="100" width="18" height="22" fill="#FF9A3D" />
    <rect x="498" y="106" width="10" height="16" fill="#FFD978" />
    <rect x="500" y="92" width="6" height="10" fill="#FF9A3D" />
  </>
);

export const Chest = ({ open = false }: { open?: boolean }) => (
  <>
    <rect x="92" y="162" width="52" height="24" fill="#A9672F" />
    <rect x="92" y="162" width="52" height="4" fill="#5E3718" />
    {open ? (
      <>
        <rect x="92" y="134" width="52" height="10" fill="#C98544" />
        <rect x="98" y="154" width="40" height="8" fill="#FFC93C" />
        <rect x="104" y="148" width="10" height="8" fill="#FFF0B0" />
        <rect x="122" y="146" width="10" height="10" fill="#FFF0B0" />
      </>
    ) : (
      <>
        <rect x="92" y="150" width="52" height="12" fill="#C98544" />
        <rect x="112" y="156" width="12" height="16" fill="#FFC93C" />
      </>
    )}
  </>
);

/** Top left corner of each coin. */
export const COINS = [
  [352, 216],
  [382, 196],
  [412, 216],
] as const;

export const Coin = ({ x, y }: { x: number; y: number }) => (
  <>
    <rect x={x} y={y} width="12" height="16" fill="#FFC93C" />
    <rect x={x + 4} y={y + 3} width="4" height="10" fill="#FFF0B0" />
  </>
);

/** Standing on 0, 0. */
export const Hero = () => (
  <>
    <rect x="-18" y="-52" width="40" height="28" fill="#F2E9D0" />
    <rect x="-6" y="-44" width="28" height="12" fill="#17223E" />
    <rect x="12" y="-41" width="6" height="6" fill="#7FE0B4" />
    <rect x="-14" y="-24" width="32" height="16" fill="#E5533D" />
    <rect x="-14" y="-8" width="10" height="8" fill="#17223E" />
    <rect x="8" y="-8" width="10" height="8" fill="#17223E" />
    <rect x="22" y="-30" width="30" height="6" fill="#C9D3E6" />
    <rect x="20" y="-34" width="6" height="16" fill="#A9672F" />
  </>
);

/** Standing on 0, 0. */
export const Pink = () => (
  <>
    <rect x="-25" y="-26" width="50" height="26" fill="#EE6C9B" />
    <rect x="-17" y="-36" width="34" height="12" fill="#EE6C9B" />
    <rect x="-15" y="-22" width="8" height="10" fill="#17223E" />
    <rect x="5" y="-22" width="8" height="10" fill="#17223E" />
  </>
);

export const Hearts = ({ lives = 3 }: { lives?: number }) =>
  [24, 54, 84].map((x, at) => (
    <path
      key={x}
      d={`M${x} 24 h6 v4 h4 v-4 h6 v4 h4 v8 h-4 v4 h-4 v4 h-4 v-4 h-4 v-4 h-4 v-8 z`}
      fill={at < lives ? "#F0565B" : "#33507F"}
    />
  ));

/** A moment of the game, without the score. */
export const StillGame = () => (
  <>
    <Scenery />
    <Chest />
    {COINS.map(([x, y]) => (
      <Coin key={x} x={x} y={y} />
    ))}
    <g transform="translate(571 284)">
      <Pink />
    </g>
    <g transform="translate(272 284)">
      <Hero />
    </g>
  </>
);

/** The game on the TV. */
export const Game = () => (
  <>
    <StillGame />
    <Hearts />
    <Coin x={552} y={22} />
    <text x="574" y="37" fontFamily="'Overpass Mono Variable', monospace" fontSize="18" fontWeight="700" fill="#F2F3F7">x12</text>
  </>
);
