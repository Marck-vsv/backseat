import { useI18n } from "./i18n.tsx";

/** The game on the TV. Drawn on a 640 by 360 area. */
export function Game() {
  return (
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
      <rect x="92" y="150" width="52" height="36" fill="#A9672F" />
      <rect x="92" y="150" width="52" height="12" fill="#C98544" />
      <rect x="92" y="162" width="52" height="4" fill="#5E3718" />
      <rect x="112" y="156" width="12" height="16" fill="#FFC93C" />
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
      <rect x="352" y="216" width="12" height="16" fill="#FFC93C" />
      <rect x="356" y="219" width="4" height="10" fill="#FFF0B0" />
      <rect x="382" y="196" width="12" height="16" fill="#FFC93C" />
      <rect x="386" y="199" width="4" height="10" fill="#FFF0B0" />
      <rect x="412" y="216" width="12" height="16" fill="#FFC93C" />
      <rect x="416" y="219" width="4" height="10" fill="#FFF0B0" />
      <rect x="254" y="232" width="40" height="28" fill="#F2E9D0" />
      <rect x="266" y="240" width="28" height="12" fill="#17223E" />
      <rect x="284" y="243" width="6" height="6" fill="#7FE0B4" />
      <rect x="258" y="260" width="32" height="16" fill="#E5533D" />
      <rect x="258" y="276" width="10" height="8" fill="#17223E" />
      <rect x="280" y="276" width="10" height="8" fill="#17223E" />
      <rect x="294" y="254" width="30" height="6" fill="#C9D3E6" />
      <rect x="292" y="250" width="6" height="16" fill="#A9672F" />
      <rect x="546" y="258" width="50" height="26" fill="#EE6C9B" />
      <rect x="554" y="248" width="34" height="12" fill="#EE6C9B" />
      <rect x="556" y="262" width="8" height="10" fill="#17223E" />
      <rect x="576" y="262" width="8" height="10" fill="#17223E" />
      <path d="M24 24 h6 v4 h4 v-4 h6 v4 h4 v8 h-4 v4 h-4 v4 h-4 v-4 h-4 v-4 h-4 v-8 z" fill="#F0565B" />
      <path d="M54 24 h6 v4 h4 v-4 h6 v4 h4 v8 h-4 v4 h-4 v4 h-4 v-4 h-4 v-4 h-4 v-8 z" fill="#F0565B" />
      <path d="M84 24 h6 v4 h4 v-4 h6 v4 h4 v8 h-4 v4 h-4 v4 h-4 v-4 h-4 v-4 h-4 v-8 z" fill="#F0565B" />
      <rect x="552" y="22" width="12" height="16" fill="#FFC93C" />
      <rect x="556" y="25" width="4" height="10" fill="#FFF0B0" />
      <text x="574" y="37" fontFamily="'Overpass Mono Variable', monospace" fontSize="18" fontWeight="700" fill="#F2F3F7">x12</text>
    </>
  );
}

export function LivingRoom() {
  const { t } = useI18n();
  return (
    <div className="living-room">
      <svg viewBox="0 0 1280 820" preserveAspectRatio="xMidYMid slice" role="img" aria-label={t("scene")}>
        <rect width="1280" height="820" fill="var(--wall)" />
        <path d="M470 0 H1280 V640 H380 Z" fill="var(--wall-lit)" />
        <rect y="610" width="1280" height="210" fill="var(--floor)" />
        <rect x="66" y="70" width="180" height="230" rx="6" fill="var(--wood)" />
        <rect x="80" y="84" width="152" height="202" fill="#D2A958" />
        <path d="M80 286 V220 L130 160 L170 210 L196 182 L232 226 V286 Z" fill="#4C3535" />
        <circle cx="190" cy="130" r="18" fill="#F3EBE9" />
        <rect x="300" y="150" width="190" height="12" fill="var(--wood)" />
        <path d="M316 150 V96 H336 V150 Z M340 150 V84 H356 V150 Z M362 150 V102 H384 V150 Z" fill="#E5533D" />
        <path d="M396 150 V110 H440 V150 Z" fill="#D9BBA3" />
        <path d="M446 150 V92 H466 V150 Z" fill="#FFC93C" />
        <rect x="520" y="546" width="720" height="84" rx="8" fill="var(--stand)" />
        <rect x="560" y="570" width="150" height="34" rx="5" fill="var(--drawer)" />
        <circle cx="690" cy="587" r="5" fill="#D9BBA3" />
        <path d="M830 460 H930 L950 548 H810 Z" fill="#121014" />
        <rect x="546" y="82" width="668" height="388" rx="14" fill="#121014" />
        <svg x="560" y="96" width="640" height="360" viewBox="0 0 640 360">
          <Game />
        </svg>
        <path d="M340 820 V730 Q340 690 384 690 H400 V676 Q400 640 440 640 H1200 Q1240 640 1240 676 V690 H1280 V820 Z" fill="var(--couch)" />
        <path d="M400 690 V820 M680 646 V820 M960 646 V820 M1240 690 V820" stroke="var(--seam)" strokeWidth="6" fill="none" />
        <path d="M724 648 Q716 586 742 566 L744 528 L772 552 Q790 548 806 552 L834 528 L836 566 Q862 586 854 648 Z" fill="var(--fur)" />
        <path d="M762 566 H768 V590 H762 Z M810 566 H816 V590 H810 Z" fill="var(--stripe)" />
        <path d="M786 562 H792 V592 H786 Z" fill="var(--streak)" />
        <path d="M1096 650 L1086 580 H1174 L1164 650 Z" fill="#F3EBE9" />
        <path d="M1104 580 H1118 L1121 650 H1112 Z M1138 580 H1152 L1147 650 H1138 Z" fill="#E5533D" />
        <path d="M1084 582 Q1080 562 1100 564 Q1104 546 1122 554 Q1134 540 1148 556 Q1168 550 1166 568 Q1180 570 1176 582 Z" fill="#FFE9A8" />
        <path d="M620 470 l-6 34 l34 -34 Z" fill="#F3EBE9" />
        <rect x="566" y="400" width="284" height="76" rx="18" fill="#F3EBE9" />
        <text x="588" y="429" fontSize="16" fontWeight="700" fill="#8E3F5B">Ana</text>
        <text x="588" y="456" fontSize="23" fontWeight="800" fill="#2A262C">{t("scene_chest")}</text>
        <path d="M900 420 l-6 34 l34 -34 Z" fill="#F3EBE9" />
        <rect x="872" y="350" width="196" height="76" rx="18" fill="#F3EBE9" />
        <text x="892" y="379" fontSize="16" fontWeight="700" fill="#2C648A">Téo</text>
        <text x="892" y="406" fontSize="23" fontWeight="800" fill="#2A262C">{t("scene_jump")}</text>
        <path d="M1000 532 l-6 34 l34 -34 Z" fill="#F3EBE9" />
        <rect x="958" y="462" width="274" height="76" rx="18" fill="#F3EBE9" />
        <text x="978" y="491" fontSize="16" fontWeight="700" fill="#73571F">Lia</text>
        <text x="978" y="518" fontSize="23" fontWeight="800" fill="#2A262C">{t("scene_over")}</text>
      </svg>
    </div>
  );
}
