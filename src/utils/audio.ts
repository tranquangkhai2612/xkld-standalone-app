class SoundEffects {
  private ctx: AudioContext | null = null;
  private soundEnabled: boolean = true;
  private speechTimeoutId: number | null = null;
  private speechSessionId: number = 0;

  private initContext() {
    if (!this.ctx && typeof window !== 'undefined') {
      const AudioCtx =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (AudioCtx) {
        this.ctx = new AudioCtx();
      }
    }
    if (this.ctx && this.ctx.state === 'suspended') {
      void this.ctx.resume();
    }
  }

  public setSoundEnabled(enabled: boolean) {
    this.soundEnabled = enabled;
  }

  /**
   * Resonant wooden temple block (Mokugyo) sound for correct answers
   */
  public playCorrectSound() {
    if (!this.soundEnabled) return;
    try {
      this.initContext();
      if (!this.ctx) return;

      const now = this.ctx.currentTime;
      const osc = this.ctx.createOscillator();
      const gain = this.ctx.createGain();
      osc.type = 'triangle';
      osc.frequency.setValueAtTime(580, now);
      osc.frequency.exponentialRampToValueAtTime(260, now + 0.12);

      gain.gain.setValueAtTime(0.36, now);
      gain.gain.exponentialRampToValueAtTime(0.001, now + 0.16);

      osc.connect(gain);
      gain.connect(this.ctx.destination);
      osc.start(now);
      osc.stop(now + 0.18);
    } catch {
      // ignore audio errors
    }
  }

  /**
   * Gentle temple bell (Rin) chime for streaks
   */
  public playStreakSound() {
    if (!this.soundEnabled) return;
    try {
      this.initContext();
      if (!this.ctx) return;

      const now = this.ctx.currentTime;
      [880, 1320, 1760].forEach((freq, idx) => {
        const osc = this.ctx!.createOscillator();
        const gain = this.ctx!.createGain();
        osc.type = 'sine';
        osc.frequency.setValueAtTime(freq, now + idx * 0.06);
        gain.gain.setValueAtTime(0.18 / (idx + 1), now + idx * 0.06);
        gain.gain.exponentialRampToValueAtTime(0.001, now + 0.65);
        osc.connect(gain);
        gain.connect(this.ctx!.destination);
        osc.start(now + idx * 0.06);
        osc.stop(now + 0.7);
      });
    } catch {
      // ignore
    }
  }

  /**
   * Soft low gong tone for wrong answers
   */
  public playIncorrectSound() {
    if (!this.soundEnabled) return;
    try {
      this.initContext();
      if (!this.ctx) return;

      const now = this.ctx.currentTime;
      const osc = this.ctx.createOscillator();
      const gain = this.ctx.createGain();
      osc.type = 'sine';
      osc.frequency.setValueAtTime(220, now);
      osc.frequency.exponentialRampToValueAtTime(140, now + 0.32);

      gain.gain.setValueAtTime(0.26, now);
      gain.gain.exponentialRampToValueAtTime(0.001, now + 0.36);

      osc.connect(gain);
      gain.connect(this.ctx.destination);
      osc.start(now);
      osc.stop(now + 0.38);
    } catch {
      // ignore
    }
  }

  public cancelSpeech() {
    this.speechSessionId++;
    if (this.speechTimeoutId !== null) {
      window.clearTimeout(this.speechTimeoutId);
      this.speechTimeoutId = null;
    }
    if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
      try {
        window.speechSynthesis.cancel();
      } catch {
        // ignore
      }
    }
  }

  public speakJapanese(text: string) {
    this.speakJapaneseRepeated(text, 1);
  }

  public speakJapaneseRepeated(text: string, count: number = 3, delayBetweenMs: number = 480) {
    if (typeof window === 'undefined' || !('speechSynthesis' in window)) {
      return;
    }

    this.cancelSpeech();
    const sessionId = this.speechSessionId;

    let clean = text.trim();
    if (clean.includes('/')) {
      clean = clean.split('/')[0].trim();
    }
    clean = clean.replace(/^[～~]/, '').trim();
    if (!clean) return;

    let remaining = count;

    const speakIteration = () => {
      if (this.speechSessionId !== sessionId || remaining <= 0) return;

      try {
        const utterance = new SpeechSynthesisUtterance(clean);
        utterance.lang = 'ja-JP';
        utterance.rate = 0.86;
        utterance.pitch = 1.0;

        const voices = window.speechSynthesis.getVoices();
        const jaVoice = voices.find((v) => v.lang.startsWith('ja') || v.lang.includes('JP'));
        if (jaVoice) {
          utterance.voice = jaVoice;
        }

        const next = () => {
          if (this.speechSessionId !== sessionId) return;
          remaining--;
          if (remaining > 0) {
            this.speechTimeoutId = window.setTimeout(speakIteration, delayBetweenMs);
          }
        };

        utterance.onend = next;
        utterance.onerror = next;
        window.speechSynthesis.speak(utterance);
      } catch {
        // ignore speech errors
      }
    };

    speakIteration();
  }
}

export const soundFx = new SoundEffects();
