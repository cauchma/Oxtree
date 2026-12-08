import { TRANSLATIONS } from './i18n.js';
import { THEMES, THEME_GROUPS } from './themes.js';

const STORAGE_LANG_KEY = 'oxtree-lang';

const SHOT_ORDER = ['graph', 'detail', 'branches', 'changes', 'search', 'console'];

const SHOTS = {
  graph: {
    webp: 'assets/screenshots/graph-main.webp',
    png: 'assets/screenshots/graph-main.png',
    titleKey: 'views.tab.graph',
    captionKey: 'views.caption.graph',
    altKey: 'views.alt.graph',
  },
  detail: {
    webp: 'assets/screenshots/commit-detail.webp',
    png: 'assets/screenshots/commit-detail.png',
    titleKey: 'views.tab.detail',
    captionKey: 'views.caption.detail',
    altKey: 'views.alt.detail',
  },
  branches: {
    webp: 'assets/screenshots/branches-sidebar.webp',
    png: 'assets/screenshots/branches-sidebar.png',
    titleKey: 'views.tab.branches',
    captionKey: 'views.caption.branches',
    altKey: 'views.alt.branches',
  },
  changes: {
    webp: 'assets/screenshots/changes-staging.webp',
    png: 'assets/screenshots/changes-staging.png',
    titleKey: 'views.tab.changes',
    captionKey: 'views.caption.changes',
    altKey: 'views.alt.changes',
  },
  search: {
    webp: 'assets/screenshots/search-filters.webp',
    png: 'assets/screenshots/search-filters.png',
    titleKey: 'views.tab.search',
    captionKey: 'views.caption.search',
    altKey: 'views.alt.search',
  },
  console: {
    webp: 'assets/screenshots/git-console.webp',
    png: 'assets/screenshots/git-console.png',
    titleKey: 'views.tab.console',
    captionKey: 'views.caption.console',
    altKey: 'views.alt.console',
  },
};

let currentLang = 'en';
let currentThemeKey = 'classic';
let currentLightboxKey = 'graph';
let detectedOs = 'generic';

const liveRegion = document.getElementById('live-region');

function t(key) {
  return TRANSLATIONS[currentLang]?.[key] ?? TRANSLATIONS.en[key] ?? key;
}

function announce(message) {
  if (!liveRegion) return;
  liveRegion.textContent = '';
  requestAnimationFrame(() => {
    liveRegion.textContent = message;
  });
}

function detectPlatform() {
  const uaData = navigator.userAgentData?.platform ?? '';
  const raw = `${uaData} ${navigator.userAgent ?? ''}`.toLowerCase();
  if (raw.includes('win')) return 'windows';
  if (raw.includes('linux')) return 'linux';
  return 'generic';
}

/* ==========================================================================
   Internationalization (EN default / FR)
   ========================================================================== */

function readSavedLang() {
  try {
    const saved = localStorage.getItem(STORAGE_LANG_KEY);
    if (saved === 'en' || saved === 'fr') return saved;
  } catch {
    // Ignore storage errors in restricted contexts.
  }
  return 'en';
}

function saveLang(lang) {
  try {
    localStorage.setItem(STORAGE_LANG_KEY, lang);
  } catch {
    // Ignore storage errors in restricted contexts.
  }
}

const RELEASE_BASE = 'https://github.com/cauchma/Oxtree/releases/latest';

function updateHeroDownloadLabel() {
  const btn = document.getElementById('hero-download-btn');
  const label = document.getElementById('hero-download-label');
  if (!label) return;
  if (detectedOs === 'windows') {
    label.textContent = t('hero.cta.download_windows');
    if (btn) btn.href = `${RELEASE_BASE}/download/oxtree-x64-setup.exe`;
  } else if (detectedOs === 'linux') {
    label.textContent = t('hero.cta.download_linux');
    if (btn) btn.href = `${RELEASE_BASE}/download/Oxtree-x86_64.AppImage`;
  } else {
    label.textContent = t('hero.cta.download');
    if (btn) btn.href = RELEASE_BASE;
  }
}

function applyLanguage(lang, persist = true) {
  currentLang = lang === 'fr' ? 'fr' : 'en';
  document.documentElement.lang = currentLang;
  if (persist) saveLang(currentLang);

  document.title = t('meta.title');
  const metaDesc = document.querySelector('meta[name="description"]');
  if (metaDesc) metaDesc.setAttribute('content', t('meta.description'));

  for (const el of document.querySelectorAll('[data-i18n]')) {
    const key = el.getAttribute('data-i18n');
    if (key) el.textContent = t(key);
  }

  for (const el of document.querySelectorAll('[data-i18n-aria]')) {
    const key = el.getAttribute('data-i18n-aria');
    if (key) el.setAttribute('aria-label', t(key));
  }

  for (const el of document.querySelectorAll('[data-i18n-alt]')) {
    const key = el.getAttribute('data-i18n-alt');
    if (key) el.setAttribute('alt', t(key));
  }

  for (const el of document.querySelectorAll('[data-i18n-title]')) {
    const key = el.getAttribute('data-i18n-title');
    if (key) el.setAttribute('title', t(key));
  }

  for (const btn of document.querySelectorAll('.lang-btn')) {
    const isCurrent = btn.getAttribute('data-lang') === currentLang;
    btn.setAttribute('aria-pressed', String(isCurrent));
  }

  updateHeroDownloadLabel();
  renderThemePickerLabels();
  applyTheme(currentThemeKey, false);
  updateLightboxContent(currentLightboxKey);

  // Sync mobile menu toggle aria-label with current open state
  const menuBtn = document.getElementById('menu-toggle');
  if (menuBtn) {
    const expanded = menuBtn.getAttribute('aria-expanded') === 'true';
    menuBtn.setAttribute('aria-label', t(expanded ? 'nav.menu_close' : 'nav.menu_open'));
  }
}

function initLanguageSwitcher() {
  for (const btn of document.querySelectorAll('.lang-btn')) {
    btn.addEventListener('click', () => {
      const lang = btn.getAttribute('data-lang');
      if (lang && lang !== currentLang) {
        applyLanguage(lang, true);
      }
    });
  }
}

/* ==========================================================================
   Mobile Navigation
   ========================================================================== */

function initMobileMenu() {
  const toggle = document.getElementById('menu-toggle');
  const nav = document.getElementById('mobile-nav');
  if (!toggle || !nav) return;

  const setOpen = (open) => {
    toggle.setAttribute('aria-expanded', String(open));
    toggle.setAttribute('aria-label', t(open ? 'nav.menu_close' : 'nav.menu_open'));
    nav.hidden = !open;
    nav.classList.toggle('is-open', open);
  };

  toggle.addEventListener('click', () => {
    const open = toggle.getAttribute('aria-expanded') !== 'true';
    setOpen(open);
  });

  for (const link of nav.querySelectorAll('a')) {
    link.addEventListener('click', () => setOpen(false));
  }

  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && toggle.getAttribute('aria-expanded') === 'true') {
      setOpen(false);
      toggle.focus();
    }
  });
}

/* ==========================================================================
   Accessible Tabs (Views Showcase & Install Guides)
   ========================================================================== */

const tabControllers = new Map();

function initTabs() {
  for (const root of document.querySelectorAll('[data-tabs]')) {
    const tablist = root.querySelector('[role="tablist"]');
    const tabs = Array.from(root.querySelectorAll('[role="tab"]'));
    const panels = Array.from(root.querySelectorAll('[role="tabpanel"]'));
    if (!tablist || tabs.length === 0) continue;

    const selectTab = (targetTab, { moveFocus = false, scroll = true } = {}) => {
      const targetName = targetTab.getAttribute('data-tab');
      for (const tab of tabs) {
        const selected = tab === targetTab;
        tab.setAttribute('aria-selected', String(selected));
        tab.tabIndex = selected ? 0 : -1;
      }

      for (const panel of panels) {
        const matches = panel.getAttribute('data-panel') === targetName;
        if (matches) {
          panel.removeAttribute('hidden');
        } else {
          panel.hidden = 'until-found';
        }
      }

      if (moveFocus) {
        targetTab.focus();
      }
      if (scroll) {
        targetTab.scrollIntoView({ block: 'nearest', inline: 'nearest', container: 'nearest' });
      }
    };

    for (const tab of tabs) {
      tab.addEventListener('click', () => selectTab(tab, { moveFocus: false, scroll: true }));
      tab.addEventListener('keydown', (event) => {
        const index = tabs.indexOf(tab);
        let nextIndex = -1;
        if (event.key === 'ArrowRight') nextIndex = (index + 1) % tabs.length;
        else if (event.key === 'ArrowLeft') nextIndex = (index - 1 + tabs.length) % tabs.length;
        else if (event.key === 'Home') nextIndex = 0;
        else if (event.key === 'End') nextIndex = tabs.length - 1;

        if (nextIndex !== -1) {
          event.preventDefault();
          selectTab(tabs[nextIndex], { moveFocus: true, scroll: true });
        }
      });
    }

    // Sync selection if native Find-in-Page reveals a hidden="until-found" panel
    for (const panel of panels) {
      panel.addEventListener('beforematch', () => {
        const name = panel.getAttribute('data-panel');
        const matchingTab = tabs.find((tab) => tab.getAttribute('data-tab') === name);
        if (matchingTab) selectTab(matchingTab, { moveFocus: false, scroll: true });
      });
    }

    tabControllers.set(root.getAttribute('data-tabs'), {
      selectByName(name, options = { moveFocus: false, scroll: false }) {
        const matchingTab = tabs.find((tab) => tab.getAttribute('data-tab') === name);
        if (matchingTab) selectTab(matchingTab, options);
      },
    });
  }
}

/* ==========================================================================
   Native Modal Lightbox (<dialog closedby="any">)
   ========================================================================== */

function updateLightboxContent(shotKey, shouldAnnounce = false) {
  const safeKey = shotKey in SHOTS ? shotKey : SHOT_ORDER[0];
  const shot = SHOTS[safeKey];
  currentLightboxKey = safeKey;

  const index = SHOT_ORDER.indexOf(safeKey);
  const titleText = t(shot.titleKey);
  const counterText = t('lightbox.counter')
    .replace('{current}', String(index + 1))
    .replace('{total}', String(SHOT_ORDER.length));

  const titleEl = document.getElementById('lightbox-title');
  const counterEl = document.getElementById('lightbox-counter');
  const captionEl = document.getElementById('lightbox-caption');
  const sourceEl = document.getElementById('lightbox-source-webp');
  const imgEl = document.getElementById('lightbox-img');
  const liveEl = document.getElementById('lightbox-live');

  if (titleEl) titleEl.textContent = titleText;
  if (counterEl) counterEl.textContent = counterText;
  if (captionEl) captionEl.textContent = t(shot.captionKey);
  if (sourceEl) sourceEl.setAttribute('srcset', shot.webp);
  if (imgEl) {
    imgEl.src = shot.png;
    imgEl.alt = t(shot.altKey);
  }

  if (shouldAnnounce && liveEl) {
    liveEl.textContent = '';
    requestAnimationFrame(() => {
      liveEl.textContent = `${titleText} (${counterText})`;
    });
  }
}

function stepLightbox(delta) {
  const index = SHOT_ORDER.indexOf(currentLightboxKey);
  const nextIndex = (index + delta + SHOT_ORDER.length) % SHOT_ORDER.length;
  const nextKey = SHOT_ORDER[nextIndex];
  updateLightboxContent(nextKey, true);

  // Keep underlying Interface tabs in sync without scrolling the page
  const viewsTabs = tabControllers.get('views');
  if (viewsTabs) {
    viewsTabs.selectByName(nextKey, { moveFocus: false, scroll: false });
  }
}

function initLightbox() {
  const dialog = document.getElementById('lightbox');
  if (!dialog) return;

  const prevBtn = document.getElementById('lightbox-prev');
  const nextBtn = document.getElementById('lightbox-next');
  const bodyEl = document.getElementById('lightbox-body');

  for (const trigger of document.querySelectorAll('[data-lightbox-key]')) {
    trigger.addEventListener('click', () => {
      const key = trigger.getAttribute('data-lightbox-key') || 'graph';
      updateLightboxContent(key, false);
      if (typeof dialog.showModal === 'function') {
        dialog.showModal();
      } else {
        dialog.setAttribute('open', '');
      }
    });
  }

  prevBtn?.addEventListener('click', () => stepLightbox(-1));
  nextBtn?.addEventListener('click', () => stepLightbox(1));

  dialog.addEventListener('keydown', (event) => {
    if (!dialog.open) return;
    if (event.key === 'ArrowRight') {
      event.preventDefault();
      stepLightbox(1);
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      stepLightbox(-1);
    } else if (event.key === 'Home') {
      event.preventDefault();
      const firstKey = SHOT_ORDER[0];
      updateLightboxContent(firstKey, true);
      tabControllers.get('views')?.selectByName(firstKey, { moveFocus: false, scroll: false });
    } else if (event.key === 'End') {
      event.preventDefault();
      const lastKey = SHOT_ORDER[SHOT_ORDER.length - 1];
      updateLightboxContent(lastKey, true);
      tabControllers.get('views')?.selectByName(lastKey, { moveFocus: false, scroll: false });
    }
  });

  // Touch swipe left/right support on mobile
  if (bodyEl) {
    let touchStartX = null;
    let touchStartY = null;
    bodyEl.addEventListener(
      'touchstart',
      (event) => {
        if (event.touches.length !== 1) return;
        touchStartX = event.touches[0].clientX;
        touchStartY = event.touches[0].clientY;
      },
      { passive: true },
    );
    bodyEl.addEventListener(
      'touchend',
      (event) => {
        if (touchStartX === null || touchStartY === null || event.changedTouches.length !== 1) return;
        const dx = event.changedTouches[0].clientX - touchStartX;
        const dy = event.changedTouches[0].clientY - touchStartY;
        touchStartX = null;
        touchStartY = null;
        if (Math.abs(dx) > 48 && Math.abs(dx) > Math.abs(dy) * 1.4) {
          stepLightbox(dx < 0 ? 1 : -1);
        }
      },
      { passive: true },
    );
  }

  dialog.addEventListener('close', () => {
    dialog.returnValue = '';
  });

  // Fallback for browsers without <dialog closedby="any"> support (e.g., Safari)
  if (!('closedBy' in HTMLDialogElement.prototype)) {
    const isOutside = (event) => {
      const rect = dialog.getBoundingClientRect();
      return (
        event.clientX < rect.left ||
        event.clientX > rect.right ||
        event.clientY < rect.top ||
        event.clientY > rect.bottom
      );
    };
    let pressedOutside = false;
    dialog.addEventListener('pointerdown', (event) => {
      pressedOutside = isOutside(event);
    });
    dialog.addEventListener('pointerup', (event) => {
      if (pressedOutside && isOutside(event)) {
        dialog.close();
      }
      pressedOutside = false;
    });
  }
}

/* ==========================================================================
   Interactive 19-Theme Previewer (exact palettes from src/theme.rs)
   ========================================================================== */

function buildThemePicker() {
  const container = document.getElementById('theme-picker');
  if (!container) return;
  container.textContent = '';

  for (const group of THEME_GROUPS) {
    const section = document.createElement('div');
    section.className = 'theme-group';

    const title = document.createElement('h3');
    title.className = 'theme-group-title';
    title.setAttribute('data-theme-group', group.id);
    title.textContent = group.label[currentLang] ?? group.label.en;
    section.appendChild(title);

    const list = document.createElement('div');
    list.className = 'theme-group-list';

    for (const key of group.themes) {
      const palette = THEMES[key];
      if (!palette) continue;

      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'theme-chip';
      btn.setAttribute('data-theme-key', key);
      btn.setAttribute('aria-pressed', String(key === currentThemeKey));

      const swatches = document.createElement('span');
      swatches.className = 'theme-swatches';
      swatches.setAttribute('aria-hidden', 'true');

      for (const color of [palette.app_bg, palette.lanes[0], palette.lanes[1], palette.lanes[2]]) {
        const dot = document.createElement('span');
        dot.className = 'theme-swatch';
        dot.style.backgroundColor = color;
        swatches.appendChild(dot);
      }

      const nameSpan = document.createElement('span');
      nameSpan.className = 'theme-chip-label';
      nameSpan.textContent = palette.name[currentLang] ?? palette.name.en;

      btn.append(swatches, nameSpan);
      btn.addEventListener('click', () => applyTheme(key, true));
      list.appendChild(btn);
    }

    section.appendChild(list);
    container.appendChild(section);
  }
}

function renderThemePickerLabels() {
  for (const group of THEME_GROUPS) {
    const title = document.querySelector(`[data-theme-group="${group.id}"]`);
    if (title) title.textContent = group.label[currentLang] ?? group.label.en;
  }

  for (const btn of document.querySelectorAll('.theme-chip')) {
    const key = btn.getAttribute('data-theme-key');
    const palette = key ? THEMES[key] : null;
    const label = btn.querySelector('.theme-chip-label');
    if (palette && label) {
      label.textContent = palette.name[currentLang] ?? palette.name.en;
    }
  }
}

function applyTheme(themeKey, shouldAnnounce = false) {
  const palette = THEMES[themeKey] ?? THEMES.classic;
  currentThemeKey = palette.key;

  const preview = document.getElementById('ox-preview');
  if (preview) {
    preview.setAttribute('data-scheme', palette.isLight ? 'light' : 'dark');
    const vars = {
      '--pv-app-bg': palette.app_bg,
      '--pv-panel-bg': palette.panel_bg,
      '--pv-block-header': palette.block_header_bg,
      '--pv-border': palette.border,
      '--pv-ctrl-border': palette.control_border,
      '--pv-btn-bg': palette.button_bg,
      '--pv-hover-bg': palette.hover_bg,
      '--pv-text': palette.text,
      '--pv-text-2': palette.text_2,
      '--pv-text-muted': palette.text_muted,
      '--pv-sel-bg': palette.selected_bg,
      '--pv-sel-border': palette.selected_border,
      '--pv-lane-0': palette.lanes[0],
      '--pv-lane-1': palette.lanes[1],
      '--pv-lane-2': palette.lanes[2],
      '--pv-lane-3': palette.lanes[3],
      '--pv-lane-4': palette.lanes[4],
      '--pv-tag': palette.tag,
      '--pv-add': palette.add,
      '--pv-add-bg': palette.add_bg,
      '--pv-add-gutter': palette.add_gutter,
      '--pv-del': palette.del,
      '--pv-del-bg': palette.del_bg,
      '--pv-del-gutter': palette.del_gutter,
      '--pv-primary': palette.primary,
      '--pv-primary-text': palette.primary_text,
      '--pv-link': palette.link,
    };
    for (const [prop, val] of Object.entries(vars)) {
      preview.style.setProperty(prop, val);
    }
  }

  const localizedName = palette.name[currentLang] ?? palette.name.en;
  const nameEl = document.getElementById('active-theme-name');
  const descEl = document.getElementById('active-theme-desc');
  const statusThemeEl = document.getElementById('preview-status-theme');
  if (nameEl) nameEl.textContent = localizedName;
  if (descEl) descEl.textContent = palette.desc[currentLang] ?? palette.desc.en;
  if (statusThemeEl) statusThemeEl.textContent = localizedName;

  for (const btn of document.querySelectorAll('.theme-chip')) {
    const active = btn.getAttribute('data-theme-key') === currentThemeKey;
    btn.setAttribute('aria-pressed', String(active));
  }

  if (shouldAnnounce) {
    announce(t('themes.announced').replace('{name}', localizedName));
  }
}

/* ==========================================================================
   Copy Command Buttons
   ========================================================================== */

async function copyText(text) {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // Fall through to legacy textarea copy when clipboard API is denied.
    }
  }
  const textarea = document.createElement('textarea');
  textarea.value = text;
  textarea.setAttribute('readonly', '');
  textarea.style.position = 'fixed';
  textarea.style.opacity = '0';
  document.body.appendChild(textarea);
  textarea.select();
  const ok = document.execCommand('copy');
  textarea.remove();
  if (!ok) {
    throw new Error('Copy command failed');
  }
}

function initCopyButtons() {
  for (const btn of document.querySelectorAll('.copy-btn')) {
    let resetTimer = null;
    btn.addEventListener('click', async () => {
      const targetId = btn.getAttribute('data-copy-target');
      const codeEl = targetId ? document.getElementById(targetId) : null;
      if (!codeEl) return;

      try {
        await copyText(codeEl.textContent ?? '');
        const label = btn.querySelector('[data-copy-text]');
        btn.setAttribute('data-copied', 'true');
        if (label) label.textContent = t('copy.copied');
        announce(t('copy.announced'));

        if (resetTimer) clearTimeout(resetTimer);
        resetTimer = setTimeout(() => {
          btn.removeAttribute('data-copied');
          if (label) label.textContent = t('copy.label');
        }, 1800);
      } catch {
        // Silently ignore clipboard denial.
      }
    });
  }
}

/* ==========================================================================
   Boot
   ========================================================================== */

function init() {
  detectedOs = detectPlatform();
  initLanguageSwitcher();
  initMobileMenu();
  initTabs();
  initLightbox();
  buildThemePicker();
  initCopyButtons();

  // Select install tab matching visitor OS when detected
  const installTabs = tabControllers.get('install');
  if (installTabs && (detectedOs === 'windows' || detectedOs === 'linux')) {
    installTabs.selectByName(detectedOs);
  }

  applyLanguage(readSavedLang(), false);
}

if (document.readyState === 'loading') {
  document.addEventListener('DOMContentLoaded', init, { once: true });
} else {
  init();
}
