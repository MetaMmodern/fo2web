import qrcode from 'qrcode-generator';
import { trackAnalytics } from './analytics';
import { live, T } from './i18n';

// Leave an entry empty to hide that option. Only public donation/contact details belong here.
const SUPPORT = {
  patreon: 'https://www.patreon.com/metammodern/posts/buy-me-coffee-179546046',
  wallet: '0xe9a05E2d5CE1532Eb1647Ff5e6D38EaDf4F9CCCE',
  email: '',
  discord: 'metammodern',
};

function bindCopy(row: HTMLElement, value: string, onCopied: () => void) {
  row.querySelector('code')!.textContent = value;
  const feedback = row.querySelector<HTMLElement>('[role="status"]')!;
  row.querySelector('button')!.addEventListener('click', async () => {
    live(feedback, () => '');
    try {
      await navigator.clipboard.writeText(value);
    } catch {
      live(feedback, T('Could not copy. Select and copy the text manually.'));
      return;
    }
    live(feedback, T('Copied!'));
    onCopied();
  });
  row.hidden = false;
}

export function mountSupport() {
  const trigger = document.querySelector<HTMLButtonElement>('#support-trigger')!;
  const dialog = document.querySelector<HTMLDialogElement>('#dialog-support')!;
  const patreon = dialog.querySelector<HTMLAnchorElement>('#support-patreon')!;
  const crypto = dialog.querySelector<HTMLDetailsElement>('#support-crypto')!;
  const contact = dialog.querySelector<HTMLDetailsElement>('#support-contact')!;

  if (SUPPORT.patreon) {
    patreon.href = SUPPORT.patreon;
    patreon.addEventListener('click', () => trackAnalytics('patreon_clicked'));
    patreon.addEventListener('auxclick', event => {
      if (event.button === 1) trackAnalytics('patreon_clicked');
    });
    patreon.hidden = false;
  }

  if (/^0x[0-9a-fA-F]{40}$/.test(SUPPORT.wallet)) {
    const wallet = dialog.querySelector<HTMLElement>('#support-wallet')!;
    bindCopy(wallet, SUPPORT.wallet, () => trackAnalytics('crypto_address_copied'));
    crypto.addEventListener('toggle', () => {
      if (crypto.open) trackAnalytics('crypto_expanded');
    });
    const qrDetails = dialog.querySelector<HTMLDetailsElement>('#support-qr')!;
    const qrImage = qrDetails.querySelector('img')!;
    qrDetails.addEventListener('toggle', () => {
      if (!qrDetails.open) return;
      if (qrImage.hidden) {
        const qr = qrcode(0, 'M');
        qr.addData(SUPPORT.wallet);
        qr.make();
        qrImage.src = qr.createDataURL(6, 24);
        qrImage.hidden = false;
      }
      trackAnalytics('crypto_qr_opened');
    });
    crypto.hidden = false;
  }

  for (const method of ['email', 'discord'] as const) {
    const value = SUPPORT[method];
    if (!value) continue;
    const row = dialog.querySelector<HTMLElement>(`#support-${method}`)!;
    bindCopy(row, value, () => trackAnalytics('contact_copied', { method }));
    contact.hidden = false;
  }

  dialog.addEventListener('close', () => {
    for (const feedback of dialog.querySelectorAll('.support-feedback')) live(feedback, () => '');
    trigger.focus();
  });
  trigger.hidden = patreon.hidden && crypto.hidden && contact.hidden;
}
