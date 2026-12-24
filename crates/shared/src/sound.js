// Runs in a page before the page's own code, and in every frame of it. Everything the page plays goes through one level,
// on top of the page's own. It is silent until it is told a level, so nothing is ever loud first.
(() => {
  const isTop = window === window.top;
  const say = (words) => window.chrome?.webview?.postMessage(words);
  let told = { level: 0, speakers: null };

  // The things that play, held so that they can still be thrown away.
  const things = () => {
    const held = new Set();
    const known = new WeakSet();
    return {
      add(thing) {
        if (known.has(thing)) return false;
        known.add(thing);
        held.add(new WeakRef(thing));
        return true;
      },
      all() {
        const all = [];
        for (const one of held) {
          const thing = one.deref();
          if (thing) all.push(thing);
          else held.delete(one);
        }
        return all;
      },
    };
  };
  const patch = (owner, name, make) => {
    const was = Object.getOwnPropertyDescriptor(owner, name);
    Object.defineProperty(owner, name, { ...was, value: make(was.value) });
  };

  // Sound that is made in code: a last step before the speakers.
  const contexts = things();
  const lasts = new WeakMap();
  const { connect } = AudioNode.prototype;
  const last = (node) => {
    if (!(node instanceof AudioDestinationNode && node.context instanceof AudioContext)) return node;
    const { context } = node;
    if (!lasts.has(context)) {
      const gain = context.createGain();
      gain.gain.value = told.level;
      connect.call(gain, node);
      lasts.set(context, gain);
      contexts.add(context);
      place(context);
    }
    return lasts.get(context);
  };
  patch(AudioNode.prototype, 'connect', (real) => function (to, ...rest) {
    real.call(this, last(to), ...rest);
    return to instanceof AudioNode ? to : undefined;
  });
  patch(AudioNode.prototype, 'disconnect', (real) => function (...from) {
    if (from.length) from[0] = last(from[0]);
    return real.apply(this, from);
  });

  // Sound that comes from a file or a stream. The page keeps reading the volume it set itself.
  const players = things();
  const asked = new WeakMap();
  // These go on into code, and get their level there.
  const inCode = new WeakSet();
  const volume = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume');
  const own = (player) => asked.get(player) ?? 1;
  const fit = (player) => volume.set.call(player, own(player) * (inCode.has(player) ? 1 : told.level));
  const meet = (player) => {
    if (!players.add(player)) return;
    fit(player);
    place(player);
    for (const news of ['play', 'pause', 'ended', 'durationchange', 'emptied']) player.addEventListener(news, tellSong);
  };
  Object.defineProperty(HTMLMediaElement.prototype, 'volume', {
    ...volume,
    get() {
      return own(this);
    },
    set(value) {
      volume.set.call(this, value);
      asked.set(this, Number(value));
      fit(this);
      meet(this);
    },
  });
  patch(HTMLMediaElement.prototype, 'play', (real) => function () {
    meet(this);
    return real.call(this);
  });
  for (const name of ['createElement', 'createElementNS']) {
    patch(Document.prototype, name, (real) => function (...what) {
      const made = real.apply(this, what);
      if (made instanceof HTMLMediaElement) meet(made);
      return made;
    });
  }
  window.Audio = new Proxy(window.Audio, {
    construct(real, what, as) {
      const made = Reflect.construct(real, what, as);
      meet(made);
      return made;
    },
  });
  for (const news of ['loadstart', 'play']) {
    document.addEventListener(news, ({ target }) => target instanceof HTMLMediaElement && meet(target), true);
  }
  const intoCode = (player) => {
    inCode.add(player);
    meet(player);
    fit(player);
  };
  patch(AudioContext.prototype, 'createMediaElementSource', (real) => function (player) {
    const made = real.call(this, player);
    intoCode(player);
    return made;
  });
  window.MediaElementAudioSourceNode = new Proxy(window.MediaElementAudioSourceNode, {
    construct(real, what, as) {
      const made = Reflect.construct(real, what, as);
      intoCode(what[1].mediaElement);
      return made;
    },
  });

  // Speech keeps the level it began with.
  if (window.SpeechSynthesis) {
    patch(SpeechSynthesis.prototype, 'speak', (real) => function (words) {
      const was = words.volume;
      words.volume = (was < 0 ? 1 : was) * told.level;
      real.call(this, words);
      words.addEventListener('end', () => (words.volume = was), { once: true });
    });
  }

  // Which speakers. A page sees their names only where it was given leave, and stays on the usual ones otherwise.
  const devices = navigator.mediaDevices;
  let speakersId = '';
  const find = async () => {
    if (!told.speakers || !devices) return '';
    const all = await devices.enumerateDevices().catch(() => []);
    // A USB one has its maker's number after its name.
    const is = ({ label }) => label === told.speakers || label.startsWith(`${told.speakers} (`);
    const isReal = ({ kind, deviceId }) => kind === 'audiooutput' && deviceId !== 'default' && deviceId !== 'communications';
    return all.find((one) => isReal(one) && is(one))?.deviceId ?? '';
  };
  const place = (thing) => {
    if (thing.state === 'closed' || thing.sinkId === speakersId) return;
    thing.setSinkId?.(speakersId).catch(() => {});
  };
  const places = async () => {
    const found = await find();
    if (found === speakersId) return;
    speakersId = found;
    for (const thing of [...contexts.all(), ...players.all()]) place(thing);
  };
  devices?.addEventListener('devicechange', places);

  // What is playing, for the play key: what the page says of it, or else anything that isn't just a short effect.
  const LONG = 5;
  const PRESSES = { play: 'play', pause: 'pause', next: 'nexttrack', previous: 'previoustrack' };
  const handlers = new Map();
  const session = navigator.mediaSession;
  const songs = () => players.all().filter((player) => player.duration > LONG);
  let resting = [];
  // The frame that plays, when it isn't this one.
  let inside = null;
  let before = '';
  const tellUp = (song) => {
    const words = JSON.stringify(song);
    if (words === before) return;
    before = words;
    if (isTop) say(`bombers:song ${words}`);
    else window.parent.postMessage({ bombersSound: { song } }, '*');
  };
  function tellSong() {
    const long = songs();
    const isPlaying = session?.playbackState === 'playing' || long.some((player) => !player.paused);
    if (isPlaying) inside = null;
    if (inside) return;
    const works = (press) => handlers.has(PRESSES[press]) || (long.length > 0 && (press === 'play' || press === 'pause'));
    const can = Object.keys(PRESSES).filter(works);
    const { title = '', artist = '' } = session?.metadata ?? {};
    tellUp({ title: title || document.title, by: artist, is_playing: isPlaying, can });
  }
  if (session) {
    patch(MediaSession.prototype, 'setActionHandler', (real) => function (what, handler) {
      real.call(this, what, handler);
      if (handler) handlers.set(what, handler);
      else handlers.delete(what);
      tellSong();
    });
    for (const name of ['metadata', 'playbackState']) {
      const was = Object.getOwnPropertyDescriptor(MediaSession.prototype, name);
      Object.defineProperty(MediaSession.prototype, name, {
        ...was,
        set(value) {
          was.set.call(this, value);
          tellSong();
        },
      });
    }
  }
  const press = (what) => {
    if (inside) return inside.postMessage({ bombersSound: { press: what } }, '*');
    const handler = handlers.get(PRESSES[what]);
    if (handler) return handler({ action: PRESSES[what] });
    if (what === 'pause') {
      resting = songs().filter((player) => !player.paused);
      for (const player of resting) player.pause();
    } else if (what === 'play') {
      const which = resting.length ? resting : songs().slice(-1);
      for (const player of which) player.play().catch(() => {});
      resting = [];
    }
  };

  const hear = (now) => {
    told = { ...told, ...now };
    for (const context of contexts.all()) {
      if (context.state !== 'closed') lasts.get(context).gain.setTargetAtTime(told.level, context.currentTime, 0.06);
    }
    players.all().forEach(fit);
    places();
    for (let n = 0; n < window.frames.length; n++) window.frames[n].postMessage({ bombersSound: { told } }, '*');
  };

  addEventListener('message', (event) => {
    const words = event.data?.bombersSound;
    if (!words) return;
    event.stopImmediatePropagation();
    if (event.source === window.parent && !isTop) {
      if (words.told) hear(words.told);
      if (words.press) press(words.press);
    } else if (words.wants) {
      event.source.postMessage({ bombersSound: { told } }, '*');
    } else if (words.song) {
      if (words.song.is_playing) inside = event.source;
      if (inside === event.source) tellUp(words.song);
    }
  }, true);
  if (isTop) {
    Object.defineProperty(window, 'bombersSound', { value: { hear, press } });
    say('bombers:sound');
  } else {
    window.parent.postMessage({ bombersSound: { wants: true } }, '*');
  }
})();
