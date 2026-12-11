import React, { useState, useEffect, useCallback, useMemo, useRef } from 'react';
import type { AppSettings, DongDuVocabItem, QuizMode } from './types/vocabulary';
import { DONGDU_LESSONS, getCombinedVocab } from './data/dongduData';
import { soundFx } from './utils/audio';
import {
  finishCardAndSchedule,
  getSchedulerStatus,
  isTauriRuntime,
  onIntervalChanged,
  onPauseChanged,
  onPopupTriggered,
  setSchedulerInterval,
  setSchedulerPaused,
} from './utils/tauriBridge';

const STORAGE_KEY = 'xkld-standalone-settings-v1';

const DEFAULT_SETTINGS: AppSettings = {
  selectedLessons: [1, 2, 3, 4, 5, 6, 7],
  quizMode: 'ja_to_vi',
  intervalSecs: 300,
  autoSpeak: true,
  soundEffects: true,
  theme: 'zen-light',
};

const INTERVAL_PRESETS = [
  { label: '5m', secs: 300 },
  { label: '10m', secs: 600 },
  { label: '15m', secs: 900 },
  { label: '30m', secs: 1800 },
  { label: '10s (Test)', secs: 10 },
];

interface QuizOption {
  id: string;
  text: string;
  subtext?: string;
  isCorrect: boolean;
}

function loadSettings(): AppSettings {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_SETTINGS;
    return { ...DEFAULT_SETTINGS, ...JSON.parse(raw) };
  } catch {
    return DEFAULT_SETTINGS;
  }
}

function shuffleItems(items: DongDuVocabItem[]): DongDuVocabItem[] {
  const arr = [...items];
  for (let i = arr.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [arr[i], arr[j]] = [arr[j], arr[i]];
  }
  return arr;
}

function getEligiblePool(vocab: DongDuVocabItem[], mode: QuizMode): DongDuVocabItem[] {
  if (mode === 'kanji_hanviet') {
    const filtered = vocab.filter((v) => Boolean(v.kanji && v.han_viet));
    return filtered.length >= 4 ? filtered : vocab.filter((v) => Boolean(v.han_viet));
  }
  return vocab;
}

function buildOptions(
  target: DongDuVocabItem | null,
  pool: DongDuVocabItem[],
  mode: QuizMode
): QuizOption[] {
  if (!target || pool.length === 0) return [];
  const distractors = shuffleItems(pool.filter((v) => v.id !== target.id)).slice(0, 3);
  const candidates = shuffleItems([target, ...distractors]);

  return candidates.map((item) => {
    const isCorrect = item.id === target.id;
    if (mode === 'ja_to_vi') {
      return {
        id: item.id,
        text: item.vietnamese,
        subtext: item.english || (item.han_viet ? `[${item.han_viet}]` : undefined),
        isCorrect,
      };
    }
    if (mode === 'vi_to_ja') {
      return {
        id: item.id,
        text: item.kana,
        subtext: item.kanji || undefined,
        isCorrect,
      };
    }
    return {
      id: item.id,
      text: item.han_viet || item.vietnamese,
      subtext: item.vietnamese,
      isCorrect,
    };
  });
}

function formatIntervalLabel(secs: number): string {
  if (secs < 60) return `${secs}s`;
  return `${Math.round(secs / 60)}m`;
}

export const App: React.FC = () => {
  const [settings, setSettings] = useState<AppSettings>(loadSettings);
  const [showSettings, setShowSettings] = useState(false);
  const [isPaused, setIsPaused] = useState(false);
  const [browserCountdownSecs, setBrowserCountdownSecs] = useState<number | null>(null);

  const rawVocab = useMemo(
    () => getCombinedVocab(settings.selectedLessons),
    [settings.selectedLessons]
  );
  const pool = useMemo(
    () => getEligiblePool(rawVocab, settings.quizMode),
    [rawVocab, settings.quizMode]
  );

  const [queue, setQueue] = useState<DongDuVocabItem[]>(() => shuffleItems(pool));
  const [queueIndex, setQueueIndex] = useState(0);
  const [options, setOptions] = useState<QuizOption[]>(() =>
    buildOptions(queue[0] || null, pool, settings.quizMode)
  );
  const [selectedOptionId, setSelectedOptionId] = useState<string | null>(null);
  const [isAnswered, setIsAnswered] = useState(false);
  const [isCorrect, setIsCorrect] = useState(false);
  const [showCardInfo, setShowCardInfo] = useState(false);
  const [streak, setStreak] = useState(0);
  const [popupTriggerCount, setPopupTriggerCount] = useState(0);

  const autoHideTimerRef = useRef<number | null>(null);
  const awaitingPopupRef = useRef(false);

  const currentItem = queue[queueIndex] || queue[0] || null;

  // Persist settings & apply theme/sound
  useEffect(() => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
    document.documentElement.setAttribute('data-theme', settings.theme);
    soundFx.setSoundEnabled(settings.soundEffects);
  }, [settings]);

  // Sync scheduler status with Rust on mount
  useEffect(() => {
    void (async () => {
      const status = await getSchedulerStatus();
      if (status) {
        setIsPaused(status.paused);
        await setSchedulerInterval(settings.intervalSecs);
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Advance to the next card in the shuffled queue
  const advanceCard = useCallback(
    (forceReset = false) => {
      if (autoHideTimerRef.current !== null) {
        window.clearTimeout(autoHideTimerRef.current);
        autoHideTimerRef.current = null;
      }
      setIsAnswered(false);
      setSelectedOptionId(null);
      setIsCorrect(false);
      setShowCardInfo(false);

      if (forceReset || queue.length === 0 || queueIndex + 1 >= queue.length) {
        const fresh = shuffleItems(pool);
        setQueue(fresh);
        setQueueIndex(0);
        setOptions(buildOptions(fresh[0] || null, pool, settings.quizMode));
      } else {
        const nextIdx = queueIndex + 1;
        setQueueIndex(nextIdx);
        setOptions(buildOptions(queue[nextIdx] || null, pool, settings.quizMode));
      }
    },
    [pool, queue, queueIndex, settings.quizMode]
  );

  // Re-build queue when lesson selection or quiz mode changes
  useEffect(() => {
    const fresh = shuffleItems(pool);
    setQueue(fresh);
    setQueueIndex(0);
    setOptions(buildOptions(fresh[0] || null, pool, settings.quizMode));
    setIsAnswered(false);
    setSelectedOptionId(null);
    setIsCorrect(false);
    setShowCardInfo(false);
  }, [pool, settings.quizMode]);

  // Listen to Rust Tauri events
  useEffect(() => {
    let unlistenPopup: (() => void) | undefined;
    let unlistenInterval: (() => void) | undefined;
    let unlistenPause: (() => void) | undefined;

    void onPopupTriggered(() => {
      awaitingPopupRef.current = false;
      setPopupTriggerCount((c) => c + 1);
      advanceCard(false);
    }).then((fn) => {
      unlistenPopup = fn;
    });

    void onIntervalChanged((secs) => {
      setSettings((prev) => ({ ...prev, intervalSecs: secs }));
    }).then((fn) => {
      unlistenInterval = fn;
    });

    void onPauseChanged((paused) => {
      setIsPaused(paused);
    }).then((fn) => {
      unlistenPause = fn;
    });

    return () => {
      unlistenPopup?.();
      unlistenInterval?.();
      unlistenPause?.();
    };
  }, [advanceCard]);

  // Auto-speak 3x when a new Japanese-prompt card appears
  useEffect(() => {
    if (!currentItem || !settings.autoSpeak) return;
    if (settings.quizMode !== 'ja_to_vi' && settings.quizMode !== 'kanji_hanviet') return;

    const text = currentItem.kana || currentItem.kanji || '';
    soundFx.speakJapaneseRepeated(text, 3);

    return () => {
      soundFx.cancelSpeech();
    };
  }, [currentItem, popupTriggerCount, settings.autoSpeak, settings.quizMode]);

  // Browser preview fallback countdown (only when not inside Tauri)
  useEffect(() => {
    if (isTauriRuntime() || browserCountdownSecs === null) return;
    if (browserCountdownSecs <= 0) {
      setBrowserCountdownSecs(null);
      setPopupTriggerCount((c) => c + 1);
      advanceCard(false);
      return;
    }
    const id = window.setTimeout(() => {
      setBrowserCountdownSecs((s) => (s !== null ? s - 1 : null));
    }, 1000);
    return () => window.clearTimeout(id);
  }, [browserCountdownSecs, advanceCard]);

  // Hide popup and start the 5-minute countdown in Rust
  const finishCardAndStartCountdown = useCallback(
    (delaySecs = settings.intervalSecs) => {
      if (autoHideTimerRef.current !== null) {
        window.clearTimeout(autoHideTimerRef.current);
        autoHideTimerRef.current = null;
      }
      soundFx.cancelSpeech();
      awaitingPopupRef.current = true;

      if (isTauriRuntime()) {
        void finishCardAndSchedule(delaySecs);
      } else {
        setBrowserCountdownSecs(delaySecs);
      }
    },
    [settings.intervalSecs]
  );

  const handleSelectOption = useCallback(
    (opt: QuizOption) => {
      if (isAnswered || !currentItem) return;

      setSelectedOptionId(opt.id);
      setIsAnswered(true);
      setIsCorrect(opt.isCorrect);

      if (opt.isCorrect) {
        soundFx.playCorrectSound();
        const nextStreak = streak + 1;
        setStreak(nextStreak);
        if (nextStreak % 5 === 0) {
          soundFx.playStreakSound();
        }
        // Automatically hide and start the 5-minute countdown after 1.2s
        autoHideTimerRef.current = window.setTimeout(() => {
          finishCardAndStartCountdown(settings.intervalSecs);
        }, 1200);
      } else {
        soundFx.playIncorrectSound();
        setStreak(0);
        // Re-queue the missed word 3–5 cards later so it gets reviewed again
        setQueue((prev) => {
          const insertOffset = Math.min(prev.length, queueIndex + 4);
          const next = [...prev];
          next.splice(insertOffset, 0, currentItem);
          return next;
        });
      }
    },
    [isAnswered, currentItem, streak, finishCardAndStartCountdown, settings.intervalSecs, queueIndex]
  );

  // Keyboard shortcuts: 1-4 options, Space peek card, R replay audio, Esc snooze
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key >= '1' && e.key <= '4' && !isAnswered) {
        const idx = Number(e.key) - 1;
        if (options[idx]) {
          e.preventDefault();
          handleSelectOption(options[idx]);
        }
      } else if (e.code === 'Space' && currentItem) {
        e.preventDefault();
        setShowCardInfo((p) => !p);
      } else if ((e.key === 'r' || e.key === 'R') && currentItem) {
        e.preventDefault();
        soundFx.speakJapaneseRepeated(currentItem.kana || currentItem.kanji || '', 3);
      } else if (e.key === 'Escape') {
        e.preventDefault();
        finishCardAndStartCountdown(settings.intervalSecs);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [isAnswered, options, currentItem, handleSelectOption, finishCardAndStartCountdown, settings.intervalSecs]);

  const toggleLesson = (lessonNum: number) => {
    setSettings((prev) => {
      const exists = prev.selectedLessons.includes(lessonNum);
      if (exists && prev.selectedLessons.length === 1) {
        return prev; // Keep at least 1 lesson active
      }
      const next = exists
        ? prev.selectedLessons.filter((n) => n !== lessonNum)
        : [...prev.selectedLessons, lessonNum].sort((a, b) => a - b);
      return { ...prev, selectedLessons: next };
    });
  };

  const handleChangeInterval = (secs: number) => {
    setSettings((prev) => ({ ...prev, intervalSecs: secs }));
    void setSchedulerInterval(secs);
  };

  const handleTogglePause = () => {
    const next = !isPaused;
    setIsPaused(next);
    void setSchedulerPaused(next);
  };

  const progressPct =
    queue.length > 0 ? Math.round((Math.min(queueIndex + 1, queue.length) / queue.length) * 100) : 0;

  return (
    <div className="popup-shell">
      {/* Compact Top Control Bar */}
      <header className="popup-topbar">
        <div className="topbar-left">
          <button
            type="button"
            className={`chip-btn ${showSettings ? 'active' : ''}`}
            onClick={() => setShowSettings((p) => !p)}
            title="Lessons & schedule settings"
          >
            ⚙ {settings.selectedLessons.length === DONGDU_LESSONS.length ? 'All Lessons' : `L${settings.selectedLessons.join(',')}`}
          </button>

          <button
            type="button"
            className={`chip-btn ${settings.autoSpeak ? 'active' : ''}`}
            onClick={() => {
              const next = !settings.autoSpeak;
              if (!next) soundFx.cancelSpeech();
              setSettings((p) => ({ ...p, autoSpeak: next }));
            }}
            title="Toggle auto-speak 3x"
          >
            {settings.autoSpeak ? '🔊 3x' : '🔈 Off'}
          </button>
        </div>

        <div className="topbar-right">
          <div className="status-pill" title="Current progress and streak">
            <span>
              <strong>{Math.min(queueIndex + 1, queue.length)}</strong>/{queue.length}
            </span>
            <span>🔥 {streak}</span>
          </div>

          <button
            type="button"
            className="snooze-pill"
            onClick={() => finishCardAndStartCountdown(settings.intervalSecs)}
            title={`Hide and remind again in ${formatIntervalLabel(settings.intervalSecs)}`}
          >
            Hide ({formatIntervalLabel(settings.intervalSecs)})
          </button>
        </div>
      </header>

      {/* Progress Track */}
      <div className="progress-track">
        <div className="progress-fill" style={{ width: `${progressPct}%` }} />
      </div>

      {/* Collapsible Settings Panel */}
      {showSettings && (
        <section className="settings-panel" aria-label="Settings">
          <div className="settings-row">
            <span className="settings-label">Lessons</span>
            <div className="pill-group">
              {DONGDU_LESSONS.map((lesson) => {
                const num = lesson.metadata.lesson;
                const active = settings.selectedLessons.includes(num);
                return (
                  <button
                    key={num}
                    type="button"
                    className={`select-pill ${active ? 'active' : ''}`}
                    onClick={() => toggleLesson(num)}
                  >
                    L{num}
                  </button>
                );
              })}
            </div>
          </div>

          <div className="settings-row">
            <span className="settings-label">Practice Mode</span>
            <div className="pill-group">
              {(
                [
                  { id: 'ja_to_vi', label: 'JA → Meaning' },
                  { id: 'vi_to_ja', label: 'Meaning → JA' },
                  { id: 'kanji_hanviet', label: 'Kanji ↔ Hán-Việt' },
                ] as const
              ).map((m) => (
                <button
                  key={m.id}
                  type="button"
                  className={`select-pill ${settings.quizMode === m.id ? 'active' : ''}`}
                  onClick={() => setSettings((p) => ({ ...p, quizMode: m.id }))}
                >
                  {m.label}
                </button>
              ))}
            </div>
          </div>

          <div className="settings-row">
            <span className="settings-label">Popup Interval (After Finish)</span>
            <div className="pill-group">
              {INTERVAL_PRESETS.map((preset) => (
                <button
                  key={preset.secs}
                  type="button"
                  className={`select-pill ${settings.intervalSecs === preset.secs ? 'active' : ''}`}
                  onClick={() => handleChangeInterval(preset.secs)}
                >
                  {preset.label}
                </button>
              ))}
            </div>
          </div>

          <div className="settings-row-inline">
            <div className="pill-group">
              <button
                type="button"
                className={`select-pill ${settings.soundEffects ? 'active' : ''}`}
                onClick={() => setSettings((p) => ({ ...p, soundEffects: !p.soundEffects }))}
              >
                {settings.soundEffects ? '🔔 SFX On' : '🔕 SFX Off'}
              </button>
              <button
                type="button"
                className={`select-pill ${settings.theme === 'zen-dark' ? 'active' : ''}`}
                onClick={() =>
                  setSettings((p) => ({
                    ...p,
                    theme: p.theme === 'zen-light' ? 'zen-dark' : 'zen-light',
                  }))
                }
              >
                {settings.theme === 'zen-dark' ? '🌙 Dark' : '☀️ Light'}
              </button>
              <button
                type="button"
                className={`select-pill ${isPaused ? 'active' : ''}`}
                onClick={handleTogglePause}
              >
                {isPaused ? '▶ Resume Timer' : '⏸ Pause Timer'}
              </button>
            </div>
          </div>
        </section>
      )}

      {/* Browser Preview Notice when running outside Tauri */}
      {!isTauriRuntime() && browserCountdownSecs !== null && (
        <div className="preview-banner">
          Browser preview: next card in <strong>{browserCountdownSecs}s</strong> (in Tauri desktop, window hides to tray)
        </div>
      )}

      {/* Main Centered Dojo Card */}
      <main className="dojo-main">
        {currentItem ? (
          <div className="dojo-card">
            {/* Clickable Word Card */}
            <div
              className={`word-target ${showCardInfo ? 'showing-info' : ''}`}
              onClick={() => setShowCardInfo((p) => !p)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  setShowCardInfo((p) => !p);
                }
              }}
              role="button"
              tabIndex={0}
              aria-label="Toggle word details"
            >
              {showCardInfo ? (
                <div className="card-reveal">
                  <div className="reveal-jp-row">
                    <span className="reveal-kana">{currentItem.kana}</span>
                    {currentItem.kanji && (
                      <span className="reveal-kanji">({currentItem.kanji})</span>
                    )}
                  </div>
                  <div className="reveal-vi">{currentItem.vietnamese}</div>
                  {currentItem.english && (
                    <div className="reveal-en">{currentItem.english}</div>
                  )}
                  {currentItem.han_viet && (
                    <div className="reveal-hanviet">Hán-Việt: {currentItem.han_viet}</div>
                  )}
                  {currentItem.notes && (
                    <div className="reveal-notes">💡 {currentItem.notes}</div>
                  )}
                </div>
              ) : (
                <>
                  {settings.quizMode === 'ja_to_vi' && (
                    <>
                      <div className="target-hiragana">{currentItem.kana}</div>
                      {currentItem.kanji && (
                        <div className="target-kanji">{currentItem.kanji}</div>
                      )}
                    </>
                  )}

                  {settings.quizMode === 'vi_to_ja' && (
                    <>
                      <div className="target-meaning-prompt">{currentItem.vietnamese}</div>
                      {currentItem.english && (
                        <div className="target-sub-hint">{currentItem.english}</div>
                      )}
                    </>
                  )}

                  {settings.quizMode === 'kanji_hanviet' && (
                    <>
                      <div className="target-hiragana">{currentItem.kana}</div>
                      {currentItem.kanji && (
                        <div className="target-kanji">{currentItem.kanji}</div>
                      )}
                      <div className="target-sub-hint">{currentItem.vietnamese}</div>
                    </>
                  )}
                </>
              )}

              <button
                type="button"
                className="speak-btn"
                onClick={(e) => {
                  e.stopPropagation();
                  soundFx.speakJapaneseRepeated(currentItem.kana || currentItem.kanji || '', 3);
                }}
                title="Pronounce 3 times (R)"
                aria-label="Pronounce Japanese word"
              >
                🔊
              </button>
            </div>

            {/* 4 Multiple-Choice Options */}
            <div className="options-grid">
              {options.map((opt, idx) => {
                let cls = 'option-btn';
                if (isAnswered) {
                  if (opt.isCorrect) cls += ' correct';
                  else if (opt.id === selectedOptionId) cls += ' incorrect';
                  else cls += ' dimmed';
                }

                return (
                  <button
                    key={opt.id}
                    type="button"
                    className={cls}
                    onClick={() => handleSelectOption(opt)}
                    disabled={isAnswered}
                  >
                    <span className="option-key">{idx + 1}</span>
                    <span className="option-main">{opt.text}</span>
                    {opt.subtext && <span className="option-sub">{opt.subtext}</span>}
                  </button>
                );
              })}
            </div>

            {/* Feedback Banner */}
            {isAnswered && (
              <div className={`feedback-box ${isCorrect ? 'correct' : 'incorrect'}`}>
                <div className="feedback-top">
                  <span className="feedback-title">
                    {isCorrect
                      ? `✓ Correct! Next card in ${formatIntervalLabel(settings.intervalSecs)}`
                      : '✕ Not quite — we will review this word again soon'}
                  </span>
                </div>

                <div className="feedback-answer">
                  <span className="jp">{currentItem.kana}</span>
                  {currentItem.kanji && <span> ({currentItem.kanji})</span>}
                  <span> — {currentItem.vietnamese}</span>
                  {currentItem.english && <span> • {currentItem.english}</span>}
                </div>

                {currentItem.notes && (
                  <div className="feedback-notes">💡 {currentItem.notes}</div>
                )}

                <div className="feedback-actions">
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() => advanceCard(false)}
                  >
                    Do 1 More
                  </button>
                  <button
                    type="button"
                    className="btn-primary"
                    onClick={() => finishCardAndStartCountdown(settings.intervalSecs)}
                  >
                    Done (Next in {formatIntervalLabel(settings.intervalSecs)})
                  </button>
                </div>
              </div>
            )}
          </div>
        ) : (
          <div className="dojo-card">
            <p>No vocabulary found for the selected lessons.</p>
          </div>
        )}
      </main>
    </div>
  );
};
