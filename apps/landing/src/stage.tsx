import { Chest, Coin, COINS, Hearts, Hero, Logo, Pink, Scenery, StillGame, useI18n } from "@backseat/ui";
import { type KeyboardEvent, useEffect, useRef, useState } from "react";

import { Avatar, Balloon, Icon, PEOPLE } from "./parts.tsx";
import { type Direction, type Friend, Platformer } from "./platformer.ts";

const CODE = "K7M2 QP9X";
const FRIENDS: Friend[] = ["ana", "teo", "lia"];
const ARROWS: Record<string, Direction> = { ArrowLeft: -1, ArrowRight: 1 };

/** A room with a game that can be played, and friends that comment on it. */
export function Stage() {
  const { t } = useI18n();
  const [game] = useState(() => new Platformer());
  const [view, setView] = useState(game.view);
  const [screen, setScreen] = useState<"own" | "teo">("own");
  const stage = useRef<HTMLDivElement>(null);
  const hero = useRef<SVGGElement>(null);
  const pink = useRef<SVGGElement>(null);
  const jump = useRef<HTMLButtonElement>(null);
  const own = screen === "own";

  useEffect(() => {
    game.onChange = setView;
    return () => {
      game.onChange = () => {};
    };
  }, [game]);

  useEffect(() => {
    if (!own || !stage.current) return;
    const calm = matchMedia("(prefers-reduced-motion: reduce)");
    let visible = true;
    const observer = new IntersectionObserver(([entry]) => {
      visible = entry?.isIntersecting ?? true;
    });
    observer.observe(stage.current);
    let last: number | undefined;
    const draw = (now: number) => {
      const seconds = Math.min(0.033, (now - (last ?? now)) / 1000);
      last = now;
      if (visible && !(game.view.demo && calm.matches)) game.step(seconds);
      const { x, y, facing } = game.hero;
      hero.current?.setAttribute("transform", `translate(${x.toFixed(1)} ${y.toFixed(1)}) scale(${facing} 1)`);
      const squashed = game.pink.alive ? "" : " scale(1.15 .25)";
      pink.current?.setAttribute("transform", `translate(${game.pink.x.toFixed(1)} 284)${squashed}`);
      frame = requestAnimationFrame(draw);
    };
    let frame = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, [game, own]);

  useEffect(() => {
    if (view.demo || !stage.current) return;
    jump.current?.focus({ preventScroll: true });
    const hidden = stage.current.getBoundingClientRect().bottom + 24 - innerHeight;
    if (hidden > 0) scrollBy(0, hidden);
  }, [view.demo]);

  const swap = () => {
    game.walk(0);
    setScreen(own ? "teo" : "own");
    game.say("teo", own ? "game_say_code" : "game_say_back");
  };
  const press = (event: KeyboardEvent) => {
    if (view.demo || !own) return;
    const direction = ARROWS[event.key];
    if (direction) game.walk(direction);
    else if (event.key !== "ArrowUp" && event.key !== " ") return;
    else if (!event.repeat) game.jump();
    event.preventDefault();
  };
  const release = (event: KeyboardEvent) => {
    if (ARROWS[event.key] === game.hero.walking) game.walk(0);
  };
  const stop = () => game.walk(0);
  const holding = (direction: Direction) => ({
    onPointerDown: () => game.walk(direction),
    onPointerUp: stop,
    onPointerLeave: stop,
    onPointerCancel: stop,
  });

  const { name: teo } = PEOPLE.teo;
  const you = t("landing_you");
  const screenOne = t("source_screen_number", { number: 1 });
  const people = [
    { ...PEOPLE.you, name: you, doing: screenOne, live: true },
    { ...PEOPLE.teo, doing: screenOne, live: true },
    { ...PEOPLE.ana, doing: t("person_here"), live: false },
    { ...PEOPLE.lia, doing: t("person_browser"), live: false },
  ];
  return (
    <div className="stage" ref={stage}>
      <div className="window">
        <div className="window-bar">
          <Logo size={22} />
          <strong>Backseat</strong>
          <span className="window-code">{t("landing_room_code", { code: CODE })}</span>
          <span className="window-lock">
            <Icon name="lock" size={18} />
            {t("encryption")}
          </span>
        </div>
        <div className="window-room">
          <div className="window-side">
            <Balloon size="code" label={t("room")} color="#7D5016">
              {CODE}
            </Balloon>
            <div className="window-people">{t("people_title", { total: people.length })}</div>
            {people.map(({ name, color, doing, live }, at) => (
              <div className="window-person" data-self={at === 0} key={name}>
                <Avatar name={name} color={color} size="list" />
                <span className="window-person-name">
                  <strong>{name}</strong>
                  <span>{doing}</span>
                </span>
                {live && <span className="window-live">{t("people_live")}</span>}
              </div>
            ))}
            <div className="window-hint">{t("people_hint")}</div>
          </div>
          <div className="window-main">
            <div className="window-screen">
              {own ? (
                <svg viewBox="0 0 640 360" role="img" aria-label={t("game_label")}>
                  <Scenery />
                  <Chest open={view.chestOpen} />
                  {COINS.map(([x, y], at) => view.coins[at] && <Coin key={x} x={x} y={y} />)}
                  <g ref={pink}>
                    <Pink />
                  </g>
                  <g ref={hero}>
                    <Hero />
                  </g>
                  <Hearts lives={view.lives} />
                  <Coin x={552} y={22} />
                  <text className="score" x="574" y="37">
                    x{view.score}
                  </text>
                </svg>
              ) : (
                <svg viewBox="0 0 640 360" role="img" aria-label={t("game_editor_label", { name: teo })}>
                  <Editor />
                </svg>
              )}
            </div>
            <div className="controls" onKeyDown={press} onKeyUp={release}>
              {own && view.demo && (
                <>
                  <button type="button" className="key key-main" onClick={() => game.play()}>
                    {t("game_play")}
                  </button>
                  <span className="controls-play">{t("game_play_hint")}</span>
                </>
              )}
              {own && !view.demo && (
                <>
                  <button type="button" className="key key-arrow" aria-label={t("game_left")} {...holding(-1)}>
                    <Icon name="left" size={24} width={3} />
                  </button>
                  <button type="button" className="key key-arrow" aria-label={t("game_right")} {...holding(1)}>
                    <Icon name="right" size={24} width={3} />
                  </button>
                  <button type="button" className="key key-main" ref={jump} onPointerDown={() => game.jump()}>
                    {t("game_jump")}
                  </button>
                  <span className="controls-keys">{t("game_keys")}</span>
                </>
              )}
              {!own && (
                <span className="controls-stream">
                  <strong>{teo}</strong>
                  <span>
                    {screenOne}, {t("quality", { height: 1080, frameRate: 30 })}
                  </span>
                </span>
              )}
              <button
                type="button"
                className="key other-screen"
                aria-label={own ? t("stream_watch_person", { name: teo }) : t("game_own_screen_label")}
                onClick={swap}
              >
                <svg viewBox="0 0 640 360" aria-hidden="true">
                  {own ? <Editor /> : <StillGame />}
                </svg>
                <span>{own ? t("stream_watch_person", { name: teo }) : t("game_own_screen")}</span>
              </button>
            </div>
          </div>
        </div>
      </div>
      <div className="friends" role="group" aria-label={t("game_lines")}>
        {FRIENDS.map((id) => {
          const { name, color, text } = PEOPLE[id];
          return (
            <div className="friend" key={id}>
              <Balloon
                // A new one plays the animation again.
                key={view.spoke === id ? view.spoken : "quiet"}
                size="medium"
                label={name}
                color={text}
                className={view.spoke === id ? "spoke" : ""}
              >
                {t(view.lines[id])}
              </Balloon>
              <Avatar name={name} color={color} size="large" />
            </div>
          );
        })}
      </div>
    </div>
  );
}

const Editor = () => (
  <>
    <rect x="0" y="0" width="640" height="360" fill="#1A2024" />
    <rect x="0" y="0" width="640" height="28" fill="#2A3237" />
    <rect x="0" y="28" width="134" height="332" fill="#21282C" />
    <rect x="134" y="28" width="116" height="24" fill="#1A2024" />
    <g strokeWidth="7" fill="none">
      <path d="M148 40 H224" stroke="#F2F3F7" strokeWidth="5" />
      <path d="M18 56 H92 M30 78 H104 M30 100 H88 M30 122 H112 M18 144 H76 M30 166 H98 M30 188 H84" stroke="#8D989F" strokeWidth="6" />
      <path d="M160 80 H204 M160 104 H186 M178 128 H222 M178 152 H214 M196 176 H242 M178 224 H226 M160 272 H190" stroke="#63D3A0" />
      <path d="M214 80 H330 M196 104 H296 M232 128 H398 M224 152 H342 M252 176 H452 M196 200 H360 M236 224 H310 M178 248 H268" stroke="#D5DAD6" />
      <path d="M340 80 H398 M306 104 H352 M408 128 H476 M352 152 H436 M320 224 H392" stroke="#FFCB2E" />
    </g>
    <rect x="134" y="296" width="506" height="64" fill="#12171A" />
    <path d="M152 316 H296 M152 338 H240" stroke="#8D989F" strokeWidth="6" />
  </>
);
