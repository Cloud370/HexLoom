// Recipe: Passive Gameflow Phase Indicator (UI-only, takes zero automated actions)
// Copy this folder into: %LOCALAPPDATA%\HexLoom\plugins\phase-indicator\

import { onGameflowPhase } from 'https://plugins/__hexloom/lcu.js';

export default function ({ id = 'phase-indicator' } = {}) {
  const existing = document.querySelector(`[data-hl="${CSS.escape(id)}"]`);
  if (existing) existing.remove();

  const badge = document.createElement('div');
  badge.dataset.hl = id;
  Object.assign(badge.style, {
    position: 'fixed',
    left: '14px',
    bottom: '14px',
    padding: '4px 10px',
    borderRadius: '6px',
    fontSize: '12px',
    fontWeight: '600',
    letterSpacing: '0.02em',
    color: '#e4e4e7',
    background: 'rgba(24, 24, 27, 0.78)',
    border: '1px solid rgba(255, 255, 255, 0.12)',
    backdropFilter: 'blur(6px)',
    pointerEvents: 'none',
    zIndex: '9999',
  });
  badge.textContent = 'LCU: ...';
  document.body.appendChild(badge);

  const unsub = onGameflowPhase((phase) => {
    badge.textContent = `LCU: ${phase}`;
    badge.style.borderColor =
      phase === 'ReadyCheck' ? 'rgba(99, 102, 241, 0.9)' : 'rgba(255, 255, 255, 0.12)';
  });

  window.addEventListener('beforeunload', () => {
    unsub();
    badge.remove();
  }, { once: true });
}
