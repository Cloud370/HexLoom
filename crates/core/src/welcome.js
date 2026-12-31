// Loaded only for an installation that has not yet seen the welcome card.
export default function welcome({ lcu, storage }) {
  let phase;
  const loading = new MutationObserver(check);
  const off = lcu.onGameflowPhase(next => { phase = next; check(); });
  document.addEventListener('visibilitychange', check);

  function check() {
    if (document.hidden || (phase !== 'None' && phase !== 'Lobby')) return;
    if (document.querySelector('body > .lol-loading-screen-container')) {
      loading.observe(document.body, { childList: true });
      return;
    }
    loading.disconnect();
    document.removeEventListener('visibilitychange', check);
    off();
    show().catch(error => console.warn('[HexLoom] Welcome failed', error));
  }

  async function show() {
    const zh = document.documentElement.lang.startsWith('zh');
    const response = await fetch('/lol-rewards/v1/celebrations/fsc', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        id: 'hexloom-welcome',
        canvas: {
          title: zh ? 'HexLoom 已就绪' : 'HexLoom is ready',
          description: '',
          buttonText: zh ? '知道了' : 'Got it',
          canvasSize: 'MEDIUM', canvasDesign: 'DEFAULT', subtitle: '', canvasBackgroundImage: '',
        },
        media: {
          introAnimation: '', introAnimationAudio: '', introLowSpecImage: '',
          loopAnimation: '', loopAnimationAudio: '', transitionAnimation: '', transitionAnimationAudio: '',
        },
        rewards: [{
          itemId: 0, image: 'https://plugins/__hexloom/logo.svg', imageOverlay: '', title: '', subtitle: '',
        }],
      }),
    });
    if (!response.ok) throw Error('Welcome request failed: ' + response.status);
    await storage.set('welcomed', true);
  }
}
