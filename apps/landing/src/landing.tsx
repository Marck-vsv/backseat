import type { MessageKey } from "@backseat/i18n";
import { readCode } from "@backseat/room";
import { Logo, StillGame, useI18n } from "@backseat/ui";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";

import noise1 from "./noise-1.svg";
import noise2 from "./noise-2.svg";
import { Avatar, Balloon, Icon, type IconName, LineIcon, PEOPLE, WindowsLogo } from "./parts.tsx";
import pixels from "./pixels.svg";
import { Stage } from "./stage.tsx";

const SOURCE = "https://github.com/Marck-vsv/backseat";
const CODE = "K7M2-QP9X";

export function Landing() {
  const { t } = useI18n();
  const page = useRef<HTMLDivElement>(null);
  useEffect(() => {
    document.title = t("landing_title");
  }, [t]);
  useEffect(() => {
    // Coming from another page, the browser looks for the section before it exists.
    document.getElementById(location.hash.slice(1))?.scrollIntoView({ behavior: "instant" });
    return enterOnScroll(page.current);
  }, []);
  return (
    <div className="landing" ref={page}>
      <div id="topo">
        <Header>
          <DownloadLink className="button-small">{t("landing_nav_download")}</DownloadLink>
        </Header>
        <Opening />
      </div>
      <main>
        <HowItWorks />
        <Sound />
        <Join />
        <Encryption />
        <Questions />
        <Ending />
      </main>
      <Footer />
    </div>
  );
}

/** What starts below the window comes in when the scroll gets there. */
function enterOnScroll(page: HTMLElement | null) {
  if (!page || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const observer = new IntersectionObserver(
    (entries) => {
      const arrived = entries.filter((entry) => entry.isIntersecting);
      arrived.forEach(({ target }, at) => {
        observer.unobserve(target);
        target.animate(
          [
            { opacity: 0, transform: "translateY(28px)" },
            { opacity: 1, transform: "none" },
          ],
          { duration: 560, delay: 70 * at, easing: "cubic-bezier(.2,.7,.2,1)", fill: "backwards" },
        );
      });
    },
    { threshold: 0.05 },
  );
  for (const element of page.querySelectorAll("[data-enter]")) {
    if (element.getBoundingClientRect().top > innerHeight) observer.observe(element);
  }
  return () => observer.disconnect();
}

const DownloadLink = ({ className, children }: { className: string; children: ReactNode }) => (
  <a className={`button ${className}`} href="/download">
    {children}
  </a>
);

const Brand = () => (
  <>
    <Logo size={32} />
    Backseat
  </>
);

/** The links also work from the download page. */
export function Header({ children }: { children?: ReactNode }) {
  const { t } = useI18n();
  return (
    <header>
      <nav className="wrap" aria-label={t("landing_nav")}>
        <a className="brand" href="/#topo">
          <Brand />
        </a>
        <span className="nav-links">
          <a href="/#como">{t("landing_nav_how")}</a>
          <a href="/#som">{t("landing_nav_sound")}</a>
          <a href="/#cifra">{t("landing_nav_encryption")}</a>
          <a href="/#duvidas">{t("landing_nav_questions")}</a>
        </span>
        <span className="nav-actions">
          <a className="nav-join" href="/#entrar">
            {t("landing_nav_join")}
          </a>
          {children}
        </span>
      </nav>
    </header>
  );
}

function Opening() {
  const { t } = useI18n();
  const strip: [IconName, MessageKey][] = [
    ["screen", "landing_strip_screens"],
    ["sound", "landing_strip_sound"],
    ["link", "landing_strip_link"],
  ];
  return (
    <div className="wrap opening">
      <div className="opening-top">
        <div className="opening-title">
          <h1>
            {t("landing_hero")}
            <br />
            <span>{t("landing_hero_gold")}</span>
          </h1>
          <p>{t("landing_hero_text")}</p>
        </div>
        <div className="opening-side">
          <p className="text">{t("landing_hero_about")}</p>
          <DownloadLink className="button-gold">
            <WindowsLogo />
            {t("landing_download")}
          </DownloadLink>
          <a className="arrow-link" href="#entrar">
            {t("landing_watch")} <Icon name="arrow" size={20} />
          </a>
          <p className="opening-free">{t("landing_free")}</p>
        </div>
      </div>
      <div className="opening-stage">
        <Stage />
      </div>
      <div className="three strip">
        {strip.map(([icon, text]) => (
          <div key={text}>
            <LineIcon name={icon} size={26} />
            {t(text)}
          </div>
        ))}
      </div>
    </div>
  );
}

interface TopicProps {
  icon: IconName;
  title: MessageKey;
  text: MessageKey;
}

function Topic({ icon, title, text }: TopicProps) {
  const { t } = useI18n();
  return (
    <>
      <LineIcon name={icon} size={24} />
      <div>
        <h3>{t(title)}</h3>
        <p>{t(text)}</p>
      </div>
    </>
  );
}

function HowItWorks() {
  const { t } = useI18n();
  const you = t("landing_you");
  return (
    <section id="como" className="light">
      <div className="wrap section">
        <div className="two heading">
          <h2 data-enter>{t("landing_how")}</h2>
          <p className="text" data-enter>
            {t("landing_how_text")}
          </p>
        </div>
        <div className="two middle">
          <ol className="lines">
            <li className="topic" data-enter>
              <Topic icon="controller" title="landing_step_create" text="landing_step_create_text" />
            </li>
            <li className="topic" data-enter>
              <Topic icon="link" title="landing_step_link" text="landing_step_link_text" />
            </li>
            <li className="topic" data-enter>
              <Topic icon="screen" title="landing_step_stream" text="landing_step_stream_text" />
            </li>
          </ol>
          <div className="invite" data-enter>
            <div className="invite-chat">
              <Avatar name={you} color={PEOPLE.you.color} size="medium" />
              <div>
                <strong>{you}</strong>
                <div>{t("landing_chat")}</div>
                <div className="invite-link">
                  {location.host}/join/
                  <wbr />
                  {CODE}
                </div>
              </div>
            </div>
            <div className="invite-room">
              <Balloon size="code" label={t("room")} color="#7D5016">
                {CODE.replace("-", " ")}
              </Balloon>
              <div className="invite-people">
                {[PEOPLE.ana, PEOPLE.teo, PEOPLE.lia, PEOPLE.rui].map(({ name, color }) => (
                  <span key={name}>
                    <Avatar name={name} color={color} size="small" />
                    {name}
                  </span>
                ))}
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

const WAVE = Array.from({ length: 40 }, (_, at) => ({
  height: 14 + ((at * at * 7 + at * 13) % 58),
  seconds: 0.8 + ((at * 37) % 60) / 100,
}));

function Sound() {
  const { t } = useI18n();
  const [on, setOn] = useState(true);
  return (
    <section id="som" className="light ruled">
      <div className="wrap section two sound">
        <div className="sound-panel" data-enter>
          <h3>{t("picker_hear")}</h3>
          <div className="sound-choice" role="group" aria-label={t("picker_sound")}>
            <button type="button" aria-pressed={on} onClick={() => setOn(true)}>
              {t("picker_sound_all")}
            </button>
            <button type="button" aria-pressed={!on} onClick={() => setOn(false)}>
              {t("picker_sound_none")}
            </button>
          </div>
          <div className="sound-programs">
            <div className="sound-row">
              <LineIcon name="controller" size={28} />
              <span>
                <strong>{t("landing_sound_programs")}</strong>
                <span>{t(on ? "landing_sound_on" : "landing_sound_off")}</span>
              </span>
            </div>
            <div className="wave" data-on={on} aria-hidden="true">
              {WAVE.map(({ height, seconds }, at) => (
                <span key={at} style={{ height: on ? height : 4, animationDuration: `${seconds}s` }} />
              ))}
            </div>
          </div>
          <div className="sound-row sound-out">
            <LineIcon name="lock" size={26} />
            <span>
              <strong>{t("picker_excluded")}</strong>
              <span>{t("picker_excluded_text")}</span>
            </span>
          </div>
        </div>
        <div className="sound-text">
          <h2 data-enter>{t("landing_sound")}</h2>
          <p className="text" data-enter>
            {t("landing_sound_text")}
          </p>
          <div className="sound-topics">
            <div className="topic" data-enter>
              <Topic icon="pause" title="landing_pause" text="landing_pause_text" />
            </div>
            <div className="topic" data-enter>
              <Topic icon="sound" title="landing_volume" text="landing_volume_text" />
            </div>
            <div className="topic" data-enter>
              <Topic icon="screen" title="landing_picture" text="landing_picture_text" />
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

function Join() {
  const { t } = useI18n();
  const id = useId();
  const [link, setLink] = useState("");
  const [submitted, setSubmitted] = useState(false);
  const code = readCode(link);
  const enter = () => {
    setSubmitted(true);
    if (code) location.assign(`/join/${code}`);
  };
  return (
    <section id="entrar" className="join">
      <div className="wrap section two middle">
        <div className="join-text">
          <h2 data-enter>{t("landing_join")}</h2>
          <p className="text" data-enter>
            {t("landing_join_text")}
          </p>
          <form
            noValidate
            onSubmit={(event) => {
              event.preventDefault();
              enter();
            }}
          >
            <label htmlFor={id}>{t("landing_join_field")}</label>
            <div className="join-field">
              <input
                id={id}
                type="text"
                value={link}
                placeholder={CODE}
                autoComplete="off"
                aria-describedby={`${id}-status`}
                onChange={(event) => {
                  setLink(event.target.value);
                  setSubmitted(false);
                }}
              />
              <button type="submit" className="button">
                {t("landing_join_submit")}
              </button>
            </div>
            <div id={`${id}-status`} className="join-status" data-problem={!code} role="status">
              {submitted &&
                (code ? t("landing_join_opening", { code: code.replace("-", " ") }) : t("join_link_missing"))}
            </div>
          </form>
        </div>
        <div className="browser" data-enter>
          <div className="browser-window">
            <div className="browser-address">
              <LineIcon name="lock" size={18} />
              <span>
                {location.host}/join/{CODE}
              </span>
            </div>
            <svg viewBox="0 0 640 360" role="img" aria-label={t("landing_browser_label")}>
              <StillGame />
            </svg>
            <div className="browser-stream">
              <span>
                <strong>{PEOPLE.ana.name}</strong>
                <span>
                  {t("source_screen_number", { number: 1 })}, {t("quality", { height: 1080, frameRate: 30 })}
                </span>
              </span>
              <Icon name="sound" size={22} />
              <span className="browser-volume" aria-hidden="true" />
            </div>
          </div>
          <div className="browser-line">
            <div data-enter>
              <Balloon size="large" label={PEOPLE.lia.name} color={PEOPLE.lia.text}>
                {t("landing_phone")}
              </Balloon>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

function Encryption() {
  const { t } = useI18n();
  return (
    <section id="cifra" className="light">
      <div className="wrap section">
        <div className="two heading heading-close">
          <h2 data-enter>{t("landing_cipher")}</h2>
          <p className="text" data-enter>
            {t("landing_cipher_text")}
          </p>
        </div>
        <div className="three pixels">
          <div data-enter>
            <img src={pixels} alt={t("landing_pixels_yours_label")} />
            <h3>{t("landing_pixels_yours")}</h3>
            <p>{t("landing_pixels_yours_text")}</p>
          </div>
          <div data-enter>
            <span className="noise">
              <img src={noise1} alt={t("landing_pixels_server_label")} />
              <img src={noise2} alt="" />
            </span>
            <h3>{t("landing_pixels_server")}</h3>
            <p>{t("landing_pixels_server_text")}</p>
          </div>
          <div data-enter>
            <img src={pixels} alt={t("landing_pixels_theirs_label")} />
            <h3>{t("landing_pixels_theirs")}</h3>
            <p>{t("landing_pixels_theirs_text")}</p>
          </div>
        </div>
        <div className="two honest">
          <div data-enter>
            <Icon name="lock" size={30} />
            <h2>{t("landing_limits")}</h2>
            <ul>
              <li>{t("landing_limits_record")}</li>
              <li>{t("landing_limits_rooms")}</li>
              <li>{t("landing_limits_server")}</li>
              <li>{t("landing_limits_device")}</li>
            </ul>
          </div>
          <div className="honest-source" data-enter>
            <Icon name="code" size={30} />
            <h2>{t("landing_source")}</h2>
            <p>{t("landing_source_text")}</p>
            <div className="honest-links">
              <a href={SOURCE}>{t("landing_source_code")}</a>
              <a href={`${SOURCE}#criptografia`}>{t("landing_source_protocol")}</a>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

const QUESTIONS: [MessageKey, MessageKey][] = [
  ["landing_ask_install", "landing_answer_install"],
  ["landing_ask_discord", "landing_answer_discord"],
  ["landing_ask_browser", "landing_answer_browser"],
  ["landing_ask_people", "landing_answer_people"],
  ["landing_ask_stream", "landing_answer_stream"],
  ["landing_ask_pc", "landing_answer_pc"],
  ["landing_ask_price", "landing_answer_price"],
];

function Questions() {
  const { t } = useI18n();
  return (
    <section id="duvidas" className="light ruled">
      <div className="wrap section two">
        <div className="questions-text">
          <h2 data-enter>{t("landing_questions")}</h2>
          <p className="text" data-enter>
            {t("landing_questions_text")}
          </p>
        </div>
        <div className="lines">
          {QUESTIONS.map(([question, answer], at) => (
            <details key={question} name="question" open={at === 0} data-enter>
              <summary>
                {t(question)}
                <span className="plus" aria-hidden="true" />
              </summary>
              <p>{t(answer)}</p>
            </details>
          ))}
        </div>
      </div>
    </section>
  );
}

function Ending() {
  const { t } = useI18n();
  return (
    <section id="baixar" className="ending">
      <div className="wrap">
        <div className="ending-top">
          <div className="ending-title">
            <h2 data-enter>{t("landing_end")}</h2>
            <p data-enter>{t("landing_end_text")}</p>
          </div>
          <div className="ending-side" data-enter>
            <DownloadLink className="button-dark">
              <WindowsLogo />
              {t("landing_download")}
            </DownloadLink>
            <div className="ending-warning">
              <Icon name="info" size={22} />
              <span>
                <strong>{t("landing_warning")}</strong> {t("landing_warning_text")}
              </span>
            </div>
            <a className="arrow-link" href="#entrar">
              {t("landing_end_join")} <Icon name="arrow" size={20} />
            </a>
          </div>
        </div>
        <svg className="ending-cat" viewBox="710 524 156 126" aria-hidden="true">
          <path d="M724 648 Q716 586 742 566 L744 528 L772 552 Q790 548 806 552 L834 528 L836 566 Q862 586 854 648 Z" fill="#6A696E" />
          <path d="M762 566 H768 V590 H762 Z M810 566 H816 V590 H810 Z" fill="#1E1D21" />
          <path d="M786 562 H792 V592 H786 Z" fill="#D2A958" />
        </svg>
      </div>
    </section>
  );
}

export function Footer() {
  const { t } = useI18n();
  return (
    <footer>
      <div className="wrap">
        <span className="brand">
          <Brand />
        </span>
        <a href={SOURCE}>GitHub</a>
        <a href={`${SOURCE}/releases/latest`}>{t("landing_versions")}</a>
        <a href="#topo">{t("landing_top")}</a>
      </div>
    </footer>
  );
}
