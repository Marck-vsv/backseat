import type { MessageKey } from "@backseat/i18n";
import { COINS } from "@backseat/ui";

export type Friend = "ana" | "teo" | "lia";
export type Direction = -1 | 0 | 1;

/** What React draws. It only changes when something happens, unlike the positions. */
export interface View {
  /** The game plays by itself until someone takes over. */
  demo: boolean;
  lives: number;
  score: number;
  coins: readonly boolean[];
  chestOpen: boolean;
  lines: Record<Friend, MessageKey>;
  /** Who spoke last. */
  spoke: Friend | undefined;
  /** How many lines were spoken. */
  spoken: number;
}

const GROUND = 284;
const CHEST_PLATFORM = 186;
const DOOR_PLATFORM = 176;
/** Left, right and top of everything that holds the hero. */
const FLOORS = [
  [0, 352, GROUND],
  [436, 640, GROUND],
  [56, 206, CHEST_PLATFORM],
  [468, 610, DOOR_PLATFORM],
] as const;
const START = 90;

const FULL = { lives: 3, score: 12, coins: [true, true, true], chestOpen: false };

const clamp = (value: number, low: number, high: number) => Math.max(low, Math.min(high, value));

export class Platformer {
  view: View = {
    ...FULL,
    demo: true,
    lines: { ana: "scene_chest", teo: "scene_jump", lia: "scene_over" },
    spoke: undefined,
    spoken: 0,
  };
  hero = { x: START, y: GROUND, speed: 0, onFloor: true, facing: 1, walking: 0 as Direction };
  pink = { x: 571, speed: -26, alive: true };
  onChange: (view: View) => void = () => {};

  #tries = 0;
  #still = 0;
  /** Lines that were already spoken in this life. */
  #said = new Set<MessageKey>();
  #blameLia = false;
  #wait = 0;
  #afterWait: (() => void) | undefined;

  play() {
    this.#wait = 0;
    this.#afterWait = undefined;
    this.#restart();
    this.#change({
      demo: false,
      lines: { ana: "scene_chest", teo: "game_say_start", lia: "game_say_started" },
      spoke: "teo",
      spoken: this.view.spoken + 1,
    });
  }

  walk(direction: Direction) {
    this.hero.walking = direction;
  }

  jump() {
    if (!this.hero.onFloor || this.#wait) return;
    this.hero.speed = -560;
    this.hero.onFloor = false;
    this.#still = 0;
  }

  say(who: Friend, line: MessageKey) {
    const { lines, spoken } = this.view;
    if (lines[who] === line) return;
    this.#change({ lines: { ...lines, [who]: line }, spoke: who, spoken: spoken + 1 });
  }

  step(seconds: number) {
    if (this.#wait > 0) {
      this.#wait -= seconds;
      if (this.#wait > 0) return;
      this.#wait = 0;
      this.#afterWait?.();
      return;
    }
    if (this.view.demo) this.#playAlone();
    this.#move(seconds);
    this.#collect();
    this.#comment();
    if (this.#meetPink()) return;

    const { hero } = this;
    const { demo } = this.view;
    if (hero.y >= 340) {
      if (demo || this.#blameLia) this.#lose("lia", "scene_over", 290);
      else this.#lose("teo", "game_say_fell", 290);
    } else if (hero.y === DOOR_PLATFORM && Math.abs(hero.x - 547) < 12) {
      this.say("teo", demo ? "game_say_demo_won" : "game_say_won");
      hero.walking = 0;
      this.#waitThen(2.4, () => {
        this.#restart();
        this.say("ana", "scene_chest");
      });
    }
  }

  /** Falls in the pit and wins, in turns. */
  #playAlone() {
    const { hero } = this;
    if (this.#tries % 2 === 0) hero.walking = 1;
    else if (hero.y === DOOR_PLATFORM) hero.walking = hero.x < 545 ? 1 : 0;
    else if (hero.x < 480) {
      hero.walking = 1;
      if (hero.x > 330 && hero.x < 352) this.jump();
    } else {
      hero.walking = 0;
      this.jump();
    }
  }

  #move(seconds: number) {
    const { hero, pink } = this;
    const { demo } = this.view;
    if (hero.walking) {
      hero.facing = hero.walking;
      this.#still = 0;
    } else this.#still += seconds;
    const pace = demo ? 105 * (hero.onFloor ? 1 : 1.6) : 170;
    hero.x = clamp(hero.x + hero.walking * pace * seconds, 18, 622);
    // The walls of the pit.
    if (hero.y > GROUND + 2) hero.x = clamp(hero.x, 366, 422);

    const before = hero.y;
    hero.speed += 1250 * seconds;
    hero.y += hero.speed * seconds;
    hero.onFloor = false;
    for (const [left, right, top] of FLOORS) {
      const crossed = hero.speed >= 0 && before <= top && hero.y >= top;
      if (!crossed || hero.x + 9 <= left || hero.x - 9 >= right) continue;
      hero.y = top;
      hero.speed = 0;
      hero.onFloor = true;
    }

    if (!pink.alive) return;
    pink.x += pink.speed * seconds;
    if (pink.x < 525 || pink.x > 605) {
      pink.x = clamp(pink.x, 525, 605);
      pink.speed *= -1;
    }
  }

  #collect() {
    const { hero } = this;
    COINS.forEach(([left, top], at) => {
      const { coins, score } = this.view;
      const [x, y] = [left + 6, top + 8];
      if (!coins[at] || Math.abs(hero.x - x) >= 24 || hero.y <= y - 10 || hero.y - 52 >= y + 10) return;
      this.#change({ score: score + 1, coins: coins.with(at, false) });
    });
    if (!this.view.chestOpen && hero.y === CHEST_PLATFORM && Math.abs(hero.x - 118) < 34) {
      this.#change({ chestOpen: true, score: this.view.score + 10 });
      this.say("ana", "game_say_chest");
    }
  }

  #comment() {
    const { hero } = this;
    const { demo } = this.view;
    if (hero.onFloor && hero.y === GROUND) {
      if (hero.walking > 0 && hero.x > 300 && hero.x < 350) this.#sayOnce("teo", "scene_jump");
      if (hero.x < 60 && !demo) this.#sayOnce("ana", "game_say_corner");
      if (hero.x > 436) this.#sayOnce("teo", "game_say_across");
    }
    if (hero.onFloor && hero.y === DOOR_PLATFORM) this.#sayOnce("lia", "game_say_above");
    if (!demo && this.#still > 6) this.#sayOnce("teo", "game_say_asleep");
  }

  /** Tells if it cost a life. */
  #meetPink(): boolean {
    const { hero, pink } = this;
    if (!pink.alive || Math.abs(hero.x - pink.x) >= 36 || hero.y <= 250 || hero.y > 290) return false;
    if (hero.speed > 60 && hero.y < 274) {
      pink.alive = false;
      hero.speed = -340;
      this.#change({ score: this.view.score + 5 });
      this.say("ana", "game_say_squashed");
      return false;
    }
    if (!hero.onFloor && hero.y <= 262) return false;
    this.#lose("ana", "game_say_bitten", 462);
    return true;
  }

  #lose(who: Friend, line: MessageKey, backAt: number) {
    const lives = this.view.lives - 1;
    this.#blameLia = !this.#blameLia;
    this.hero.walking = 0;
    this.#change({ lives });
    this.say(who, line);
    this.#waitThen(1.1, () => {
      if (lives > 0) return this.#place(this.view.demo ? START : backAt);
      this.#restart();
      this.say("lia", "game_say_lost");
    });
  }

  #waitThen(seconds: number, then: () => void) {
    this.#wait = seconds;
    this.#afterWait = () => {
      this.#afterWait = undefined;
      this.#tries++;
      then();
    };
  }

  #place(x: number) {
    Object.assign(this.hero, { x, y: GROUND, speed: 0, onFloor: true, facing: 1, walking: 0 });
    this.#said.clear();
    this.#still = 0;
  }

  #restart() {
    this.pink = { x: 571, speed: -26, alive: true };
    this.#place(START);
    this.#change(FULL);
  }

  #sayOnce(who: Friend, line: MessageKey) {
    if (this.#said.has(line)) return;
    this.#said.add(line);
    this.say(who, line);
  }

  #change(changes: Partial<View>) {
    this.view = { ...this.view, ...changes };
    this.onChange(this.view);
  }
}
