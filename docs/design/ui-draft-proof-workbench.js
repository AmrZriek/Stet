/* Interaction study only. No settings, model, clipboard, file path or target app is changed. */
(() => {
  const $ = selector => document.querySelector(selector);
  const $$ = selector => [...document.querySelectorAll(selector)];
  const changes = [
    { old: 'performence', fresh: 'performance', kind: 'Light single-word fix', state: 'use' },
    { old: 'memry', fresh: 'memory', kind: 'Light single-word fix', state: 'use' },
    { old: 'give me a sign off', fresh: 'confirm', kind: 'Broader change', state: 'use' }
  ];
  const shortcuts = [
    { key: 'F9', delivery: 'panel', strength: 'Full Correction' },
    { key: 'F10', delivery: 'silent', strength: 'Spelling Only' },
    { key: 'Shift+F9', delivery: 'panel', strength: 'Rewrite & Polish' }
  ];
  const templates = [
    { name: 'Professional Tone', instruction: 'Use a polished, professional tone while preserving the writer’s meaning.', builtin: true },
    { name: 'Dictation Cleanup', instruction: 'Clean up dictated text, punctuation, and obvious recognition errors.', builtin: true },
    { name: 'Notes', instruction: 'Convert prose to notes or preserve existing Obsidian Markdown/XML structure.', builtin: true }
  ];
  const modes = [
    { name: 'Spelling Only', instruction: 'Fix obvious typing and spelling errors.', builtin: true },
    { name: 'Full Correction', instruction: 'Correct grammar and punctuation with minimal style change.', builtin: true },
    { name: 'Rewrite & Polish', instruction: 'Improve clarity and flow while retaining the writer’s voice.', builtin: true }
  ];
  let selected = 0, selectedRecord = 148, historyPage = 0, editingShortcut = -1, editingConfig = null, toastTimer;
  let fullTextOverride = null, editKind = 'change', chatActive = false, chatTurns = [], cleanView = false, isStreaming = false;
  const originalProof = $('#review-prose').innerHTML;
  const compactReview = !!$('#review-help-sheet');
  const menu = $('#context-menu'), edit = $('#edit-sheet');
  function toast(message) {
    const node = $('#toast');
    node.textContent = message;
    node.classList.add('show');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => node.classList.remove('show'), 3600);
  }
  function showView(name) {
    $$('.view').forEach(node => node.classList.toggle('active', node.id === name));
    $$('.tabs .tab').forEach(node => node.setAttribute('aria-selected', String(node.dataset.view === name)));
    closeMenu();
    window.scrollTo(0, 0);
  }
  function showSettings(name) {
    $$('.setting-page').forEach(node => node.classList.toggle('active', node.id === 'settings-' + name));
    $$('.setting-link').forEach(node => node.setAttribute('aria-selected', String(node.dataset.settings === name)));
  }
  function renderChanges() {
    $$('.change[data-change]').forEach((node, index) => {
      const item = changes[index];
      node.querySelector('ins').textContent = item.fresh;
      node.classList.toggle('selected', index === selected);
      node.classList.toggle('kept', item.state === 'keep');
      node.classList.toggle('edited', item.state === 'edit');
      node.setAttribute('aria-label', 'Change ' + (index + 1) + ': ' + item.old + ' to ' + item.fresh + '. ' + (item.state === 'keep' ? 'Original kept' : 'Correction selected'));
    });
    const item = changes[selected];
    if ($('#inspect-title')) {
      $('#inspect-title').textContent = 'Change ' + (selected + 1) + ' of ' + changes.length + ' · ' + item.kind;
      $('#inspect-pair').textContent = item.old + ' → ' + (item.state === 'keep' ? item.old : item.fresh);
      $('#inspect-state').textContent = item.state === 'keep' ? 'Original retained' : item.state === 'edit' ? 'Replacement edited in this proof' : 'Correction selected';
    }
    const count = changes.filter(value => value.state !== 'keep').length;
    $('#review-count').textContent = count + ' suggested ' + (count === 1 ? 'change' : 'changes') + ' selected';
  }
  function selectChange(index) {
    selected = Math.max(0, Math.min(index, changes.length - 1));
    renderChanges();
  }
  function closeMenu() { menu.classList.remove('open'); }
  function openMenu(x, y) {
    menu.querySelector('[data-action="protect-term"]').hidden = !/^\S+$/.test(changes[selected].old);
    menu.style.left = Math.max(8, Math.min(x, innerWidth - 231)) + 'px';
    menu.style.top = Math.max(8, Math.min(y, innerHeight - 345)) + 'px';
    menu.classList.add('open');
    menu.querySelector('button').focus();
  }
  function openEdit() {
    closeMenu();
    editKind = 'change';
    $('#edit-heading').textContent = 'Edit this replacement';
    $('#edit-help').textContent = 'Change only the selected insertion. Enter saves; Shift+Enter adds a line; Esc cancels.';
    $('#edit-value').value = changes[selected].fresh;
    $('#edit-error').hidden = true;
    edit.classList.add('open');
    $('#edit-value').focus();
    $('#edit-value').select();
  }
  function openFullEdit() {
    editKind = 'full';
    $('#edit-heading').textContent = 'Edit all corrected text';
    $('#edit-help').textContent = 'This sample changes the full result. Keep all original text resets it. Enter saves; Shift+Enter adds a line; Esc cancels.';
    $('#edit-value').value = correctedText();
    $('#edit-error').hidden = true;
    edit.classList.add('open');
    $('#edit-value').focus();
  }
  function saveEdit() {
    const value = $('#edit-value').value.trim();
    if (!value) { $('#edit-error').hidden = false; $('#edit-value').focus(); return; }
    if (editKind === 'full') {
      fullTextOverride = value;
      $('#review-prose').textContent = value;
      if ($('.diff-key')) $('.diff-key').hidden = true;
      if ($('.change-inspector')) $('.change-inspector').hidden = true;
      $('#review-count').textContent = 'Full text edited';
      edit.classList.remove('open');
      toast('Complete sample proof edited. Keep all original text resets it.');
      return;
    }
    changes[selected].fresh = value;
    changes[selected].state = 'edit';
    edit.classList.remove('open');
    renderChanges();
    $$('.change[data-change]')[selected].focus();
    toast('Replacement updated in the sample proof');
  }
  function correctedText() {
    if (fullTextOverride !== null) return fullTextOverride;
    const value = index => changes[index].state === 'keep' ? changes[index].old : changes[index].fresh;
    return 'The algorithm ' + value(0) + ' is great, but we need to fix the ' + value(1) + ' leak before release.\n\nPlease ' + value(2) + ' when the issue is resolved.';
  }
  function sampleCopy(value) { toast('Sample copy only · ' + value.length + ' characters · clipboard unchanged'); }
  function updateChatMode() {
    $('#chat-behavior-label').textContent = $('#chat-mode').value === 'single' ? 'Single response · each message starts fresh' : 'Conversation · remembers earlier messages';
  }
  function restoreProofSurface() {
    const proof = $('#review-prose');
    proof.classList.remove('chat-output');
    if (fullTextOverride === null) {
      proof.innerHTML = originalProof;
      renderChanges();
    } else {
      proof.textContent = fullTextOverride;
      $('#review-count').textContent = 'Full text edited';
    }
  }
  function renderChat() {
    const proof = $('#review-prose');
    proof.replaceChildren();
    proof.classList.add('chat-output');
    if (!chatTurns.length) {
      const empty = document.createElement('div'); empty.className = 'chat-empty';
      const title = document.createElement('h3'); title.textContent = 'Ask about your selected text';
      const help = document.createElement('p'); help.textContent = 'The answer will use this full reading area. Type below to see the layout.';
      empty.append(title, help); proof.append(empty);
    }
    chatTurns.forEach(turn => {
      const user = document.createElement('div'); user.className = 'chat-turn user';
      const userLabel = document.createElement('strong'); userLabel.textContent = 'You';
      const userText = document.createElement('div'); userText.textContent = turn.user;
      user.append(userLabel,userText);
      const answer = document.createElement('div'); answer.className = 'chat-turn assistant';
      const answerLabel = document.createElement('strong'); answerLabel.textContent = 'Stet · illustrative layout, no model call';
      const answerText = document.createElement('div'); answerText.textContent = turn.answer;
      answer.append(answerLabel,answerText);
      proof.append(user,answer);
    });
    $('#review-count').textContent = chatTurns.length + ' sample ' + (chatTurns.length === 1 ? 'exchange' : 'exchanges');
  }
  function showChat(on) {
    chatActive = on;
    $('#chat-compose').hidden = !on;
    $('#chat-toggle').textContent = on ? 'Back to proof' : 'Custom prompt';
    $('#chat-toggle').setAttribute('aria-expanded', String(on));
    $('#chat-behavior-label').hidden = !on;
    $('#clear-chat').hidden = !on;
    if (compactReview) {
      $$('.proof-action').forEach(node => node.hidden = on);
      $('#copy-chat').hidden = !on;
    } else $('.review-actions').hidden = on;
    $('.review-toolbar').hidden = on;
    $('#review .template-strip').hidden = on;
    if (!compactReview) {
      $('.diff-key').hidden = on || fullTextOverride !== null;
      $('.change-inspector').hidden = on || fullTextOverride !== null;
      $('#review-foot').hidden = on;
      $('#chat-foot').hidden = !on;
    }
    $('#review-page-title').textContent = on ? 'Ask about selected text' : 'Review correction';
    $('#review-page-description').textContent = on ? (chatTurns.length ? 'Conversation with the local model about your selected text.' : 'Type your question below while referencing your text above.') : 'Read the result in context, keep individual words, or replace the selection in the original app.';
    $('#review-window-title').textContent = on ? 'STET / CHAT' : 'STET / REVIEW';
    $('#document-label').textContent = on ? (chatTurns.length ? 'Chat response' : 'Selected text (reference)') : 'Selected text';
    $('.review-document').setAttribute('aria-label', on ? 'Chat conversation and response' : 'Inline corrected text');
    if (on) {
      if (chatTurns.length > 0) renderChat();
      $('#chat-input').focus();
      $('#chat-input').select();
    } else {
      restoreProofSurface();
      $('#chat-toggle').focus();
    }
  }
  function toggleCleanView() {
    cleanView = !cleanView;
    $('.review-document').classList.toggle('clean-view', cleanView);
    const toggleBtn = $('#clean-toggle');
    if (toggleBtn) {
      toggleBtn.textContent = cleanView ? 'Diff view ' : 'Clean text view ';
      const kbd = document.createElement('kbd');
      kbd.className = 'sm';
      kbd.textContent = 'D';
      toggleBtn.append(kbd);
      toggleBtn.classList.toggle('selected', cleanView);
    }
    toast(cleanView ? 'Showing clean output text' : 'Showing redline diff view');
  }
  function simulateRegeneration(templateName) {
    if (isStreaming) return;
    isStreaming = true;
    const acceptBtn = $('#accept-btn');
    if (acceptBtn) {
      acceptBtn.disabled = true;
      acceptBtn.style.opacity = '0.5';
      acceptBtn.style.cursor = 'not-allowed';
    }
    const statusLabel = $('#review .window-top .status');
    const oldStatus = statusLabel ? statusLabel.innerHTML : '';
    if (statusLabel) statusLabel.innerHTML = '<i class="lamp info"></i>⏳ Streaming tokens (' + templateName + ')…';
    const proof = $('#review-prose');
    proof.innerHTML = '<p>Processing with <em>' + templateName + '</em> template<span class="typing-caret"></span></p>';
    setTimeout(() => {
      isStreaming = false;
      if (acceptBtn) {
        acceptBtn.disabled = false;
        acceptBtn.style.opacity = '1';
        acceptBtn.style.cursor = 'pointer';
      }
      if (statusLabel) statusLabel.innerHTML = oldStatus;
      restoreProofSurface();
      toast('Applied template: ' + templateName + ' (live stream completed)');
    }, 600);
  }
  function clearChat() {
    chatTurns = [];
    if (chatActive) renderChat();
  }
  function sendChat() {
    const value = $('#chat-input').value.trim();
    if (!value) { $('#chat-input').focus(); return; }
    if ($('#chat-mode').value === 'single') chatTurns = [];
    chatTurns.push({ user: value, answer: 'This is an illustrative answer area. In the running app, a local model would answer using your selected text. The HTML prototype has not run a model or changed another app.' });
    $('#chat-input').value = '';
    $('#document-label').textContent = 'Chat response';
    renderChat();
    $('#chat-input').focus();
    toast('Sample exchange shown in the main reading area · no model was run');
  }
  function reviewAction(action) {
    const item = changes[selected], highlighted = window.getSelection()?.toString().trim();
    closeMenu();
    if (action === 'use-one') { item.state = 'use'; renderChanges(); }
    else if (action === 'keep-one') { item.state = 'keep'; renderChanges(); }
    else if (action === 'edit-one') openEdit();
    else if (action === 'prev-change') { selectChange(selected - 1); $$('.change[data-change]')[selected].focus(); }
    else if (action === 'next-change') { selectChange(selected + 1); $$('.change[data-change]')[selected].focus(); }
    else if (action === 'protect-term') {
      item.state = 'keep'; renderChanges();
      toast('Sample protected term: ' + item.old + ' · no setting was saved');
    }
    else if (action === 'undo-all' || action === 'restore') {
      if (fullTextOverride !== null) {
        fullTextOverride = null;
        $('#review-prose').innerHTML = originalProof;
        if ($('.diff-key')) $('.diff-key').hidden = false;
        if ($('.change-inspector')) $('.change-inspector').hidden = false;
      }
      changes.forEach(change => change.state = 'keep'); renderChanges(); toast('All original words retained in this sample');
    }
    else if (action === 'copy-selected') sampleCopy(highlighted || (item.state === 'keep' ? item.old : item.fresh));
    else if (action === 'copy-old') sampleCopy(item.old);
    else if (action === 'copy-new') sampleCopy(item.fresh);
    else if (action === 'copy-all') sampleCopy(correctedText());
    else if (action === 'accept') toast('Sample only. A real app must verify the original target before replacement.');
    else if (action === 'dismiss') toast('Sample review closed. No other app was changed.');
    else if (action === 'menu-one') {
      const box = $$('.change[data-change]')[selected].getBoundingClientRect();
      openMenu(box.left, box.bottom + 7);
    }
  }
  function renderShortcuts() {
    const root = $('#shortcut-rows');
    root.replaceChildren();
    shortcuts.forEach((item, index) => {
      const row = document.createElement('div');
      row.className = 'shortcut-row';
      const key = document.createElement('strong'), action = document.createElement('span'), mode = document.createElement('span');
      key.textContent = item.key;
      action.textContent = item.delivery === 'panel' ? 'Open review' : 'Correct silently';
      mode.textContent = item.strength;
      const buttons = document.createElement('div'); buttons.className = 'btn-row';
      const button = document.createElement('button'); button.type = 'button'; button.className = 'btn compact';
      button.textContent = 'Edit'; button.dataset.shortcutEdit = String(index); buttons.append(button);
      row.append(key, action, mode, buttons); root.append(row);
    });
  }
  function editShortcut(index) {
    editingShortcut = index;
    const item = shortcuts[index];
    $('#shortcut-editor-title').textContent = index < 0 ? 'Add shortcut' : 'Edit shortcut';
    $('#shortcut-key').value = item?.key || '';
    $('#shortcut-delivery').value = item?.delivery || 'panel';
    $('#shortcut-strength').value = item?.strength || 'Full Correction';
    $('#shortcut-error').hidden = true;
    $('#shortcut-editor').hidden = false;
    $('#shortcut-key').focus();
  }
  function saveShortcut() {
    const key = $('#shortcut-key').value.trim();
    const error = $('#shortcut-error');
    if (!key || shortcuts.some((item, index) => index !== editingShortcut && item.key.toLowerCase() === key.toLowerCase())) {
      error.textContent = key ? 'That shortcut is already assigned in this sample.' : 'Enter a shortcut.';
      error.hidden = false; $('#shortcut-key').focus(); return;
    }
    const item = { key, delivery: $('#shortcut-delivery').value, strength: $('#shortcut-strength').value };
    if (editingShortcut < 0) shortcuts.push(item); else shortcuts[editingShortcut] = item;
    $('#shortcut-editor').hidden = true; renderShortcuts();
    toast('Sample shortcut updated · no system shortcut was registered');
  }
  function renderTemplates() {
    const root = $('#template-list'); root.replaceChildren();
    templates.forEach((item, index) => {
      const row = document.createElement('div'), title = document.createElement('strong'), detail = document.createElement('span'), actions = document.createElement('div');
      title.textContent = item.name;
      detail.textContent = item.instruction;
      actions.className = 'btn-row';
      const button = document.createElement('button');
      button.type = 'button'; button.className = 'btn compact'; button.dataset.templateEdit = String(index); button.textContent = 'Edit'; actions.append(button);
      if (index > 0) { const up = document.createElement('button'); up.type = 'button'; up.className = 'btn compact'; up.dataset.templateMove = `${index}:up`; up.textContent = '↑'; up.setAttribute('aria-label', `Move ${item.name} up`); actions.append(up); }
      if (index < templates.length - 1) { const down = document.createElement('button'); down.type = 'button'; down.className = 'btn compact'; down.dataset.templateMove = `${index}:down`; down.textContent = '↓'; down.setAttribute('aria-label', `Move ${item.name} down`); actions.append(down); }
      if (!item.builtin) { const remove = document.createElement('button'); remove.type = 'button'; remove.className = 'btn compact'; remove.dataset.templateDelete = String(index); remove.textContent = 'Delete'; actions.append(remove); }
      row.append(title, detail, actions); root.append(row);
    });
    const chips = (items, selectedName = null) => {
      const parent = items[0]?.parentNode;
      items.forEach(node => node.remove());
      templates.forEach(item => { const button = document.createElement('button'); button.type = 'button'; button.className = 'template-chip' + (selectedName === item.name ? ' selected' : ''); button.dataset.template = item.name; button.textContent = item.name; const manage = parent?.querySelector('[data-action="manage-templates"]'); parent?.insertBefore(button, manage || null); });
    };
    const review = $$('.template-strip:not(.welcome-templates) [data-template]'), welcome = $$('.welcome-templates [data-template]');
    const selectedTemplate = $('.template-chip.selected')?.dataset.template;
    chips(review, selectedTemplate); chips(welcome, selectedTemplate);
    const tray = $('.tray-subitems');
    if (tray) {
      tray.querySelectorAll('[data-template-option]').forEach(node => node.remove());
      templates.forEach(item => { const button = document.createElement('button'); button.type = 'button'; button.dataset.tray = item.name; button.dataset.templateOption = ''; button.textContent = item.name; tray.append(button); });
    }
  }
  function renderModes() {
    const root = $('#mode-list'); root.replaceChildren();
    modes.forEach((item, index) => {
      const row = document.createElement('div'), title = document.createElement('strong'), detail = document.createElement('span'), button = document.createElement('button');
      title.textContent = item.name; detail.textContent = item.instruction;
      button.type = 'button'; button.className = 'btn compact'; button.dataset.modeEdit = String(index); button.textContent = 'Edit instructions'; row.append(title, detail, button);
      if (!item.builtin) { const remove = document.createElement('button'); remove.type = 'button'; remove.className = 'btn compact'; remove.dataset.modeDelete = String(index); remove.textContent = 'Delete'; row.append(remove); }
      root.append(row);
    });
    const selectedName = $('#review-mode').value;
    $('#review-mode').replaceChildren(...modes.map(item => { const option = document.createElement('option'); option.textContent = item.name; option.value = item.name; return option; }));
    $('#review-mode').value = modes.some(item => item.name === selectedName) ? selectedName : modes[0]?.name || '';
    const selectedShortcutMode = $('#shortcut-strength').value;
    $('#shortcut-strength').replaceChildren(...modes.map(item => { const option = document.createElement('option'); option.textContent = item.name; option.value = item.name; return option; }));
    $('#shortcut-strength').value = modes.some(item => item.name === selectedShortcutMode) ? selectedShortcutMode : modes[0]?.name || '';
    const choices = $('.mode-choices'), selectedWelcome = choices.querySelector('.selected')?.dataset.welcomeMode;
    choices.replaceChildren(...modes.map(item => { const button = document.createElement('button'); button.type = 'button'; button.className = 'mode-choice' + (item.name === (modes.some(mode => mode.name === selectedWelcome) ? selectedWelcome : modes[0]?.name) ? ' selected' : ''); button.dataset.welcomeMode = item.name; button.textContent = item.name; return button; }));
    const tray = $('.tray-subitems');
    if (tray) {
      tray.querySelectorAll('[data-mode-option]').forEach(node => node.remove());
      const divider = tray.querySelector('.tray-divider');
      modes.forEach(item => { const button = document.createElement('button'); button.type = 'button'; button.dataset.tray = item.name; button.dataset.modeOption = ''; button.textContent = item.name; tray.insertBefore(button, divider); });
    }
  }
  function openConfig(type, index = -1) {
    editingConfig = { type, index };
    const item = index < 0 ? { name: '', instruction: '' } : (type === 'mode' ? modes[index] : templates[index]);
    $('#config-heading').textContent = (index < 0 ? 'Add ' : 'Edit ') + (type === 'mode' ? 'correction mode' : 'template');
    $('#config-name').value = item.name; $('#config-instruction').value = item.instruction; $('#config-error').hidden = true;
    $('#config-sheet').classList.add('open'); $('#config-name').focus();
  }
  function saveConfig() {
    const name = $('#config-name').value.trim(), instruction = $('#config-instruction').value.trim(), { type, index } = editingConfig || {};
    const list = type === 'mode' ? modes : templates;
    if (!name || !instruction || list.some((item, i) => i !== index && item.name.toLowerCase() === name.toLowerCase())) { $('#config-error').textContent = name && instruction ? 'That name is already in use.' : 'Enter a name and instruction.'; $('#config-error').hidden = false; return; }
    const item = { name, instruction, builtin: index >= 0 && list[index].builtin };
    if (index < 0) list.push(item); else list[index] = item;
    $('#config-sheet').classList.remove('open');
    if (type === 'mode') renderModes(); else renderTemplates();
    toast('Sample ' + (type === 'mode' ? 'mode' : 'template') + ' updated on this page');
  }
  const records = [
    { id:148, time:'14:02', date:'13 Sep 2026', app:'Editor', state:'Changed', mode:'Full Correction', summary:'The algorithm performence is great, but we need to fix the memry leak before release.', original:'The algorithm performence is great, but we need to fix the memry leak before release.\n\nPlease give me a sign off when the issue is resolved.', corrected:'The algorithm performance is great, but we need to fix the memory leak before release.\n\nPlease confirm when the issue is resolved.', canUndo:true },
    { id:147, time:'13:41', date:'13 Sep 2026', app:'Mail', state:'No change', mode:'Spelling Only', summary:'The draft was already clear; nothing was replaced.', original:'The draft was already clear; nothing was replaced.', corrected:null, canUndo:false },
    { id:146, time:'18:20', date:'12 Sep 2026', app:'Notes', state:'Undone', mode:'Full Correction', summary:'We was late becuase the meeting ran long.', original:'We was late becuase the meeting ran long.', corrected:'We were late because the meeting ran long.', canUndo:false },
    { id:145, time:'16:04', date:'12 Sep 2026', app:'Editor', state:'Changed', mode:'Full Correction', summary:'Please reveiw the final documnt before it ships.', original:'Please reveiw the final documnt before it ships.', corrected:'Please review the final document before it ships.', canUndo:false }
  ];
  const historyPageSize = 8;
  function historyFiltered() {
    const q = $('#history-search').value.trim().toLowerCase(), filter = $('#history-filter').value, order = $('#history-order').value;
    return records.filter(item => (filter === 'all' || item.state === filter) && (!q || (item.app + item.summary + item.original + (item.corrected || '')).toLowerCase().includes(q))).sort((a,b) => order === 'newest' ? b.id-a.id : a.id-b.id);
  }
  function renderHistory() {
    const all = historyFiltered(), pages = Math.max(1, Math.ceil(all.length / historyPageSize));
    historyPage = Math.min(historyPage, pages - 1);
    const page = all.slice(historyPage * historyPageSize, (historyPage + 1) * historyPageSize);
    if (!page.some(item => item.id === selectedRecord)) selectedRecord = page[0]?.id || 0;
    $('#history-total').textContent = all.length + ' sample ' + (all.length === 1 ? 'entry' : 'entries');
    $('#history-page-label').textContent = 'Page ' + (historyPage + 1) + ' of ' + pages;
    $('#history-prev').disabled = historyPage === 0; $('#history-next').disabled = historyPage >= pages - 1;
    const root = $('#history-rows'); root.replaceChildren();
    if (!page.length) {
      const empty = document.createElement('div'); empty.className = 'empty'; empty.textContent = 'No matching entries. Clear a filter or search for another word.'; root.append(empty);
    }
    page.forEach(item => {
      const button = document.createElement('button'); button.type = 'button'; button.className = 'history-row';
      button.dataset.record = String(item.id); button.setAttribute('aria-selected', String(item.id === selectedRecord));
      const top = document.createElement('span'); top.className = 'history-row-top'; top.textContent = '#' + item.id + ' · ' + item.app + ' · ' + item.time;
      const snippet = document.createElement('span'); snippet.className = 'snippet'; snippet.textContent = item.summary;
      const meta = document.createElement('span'); meta.className = 'small muted'; meta.textContent = item.state + ' · ' + item.mode;
      button.append(top, snippet, meta); root.append(button);
    });
    renderHistoryDetail();
  }
  function renderHistoryDetail() {
    const item = records.find(value => value.id === selectedRecord), root = $('#history-detail');
    root.replaceChildren();
    if (!item) { root.textContent = 'Choose an entry to see its complete text.'; return; }
    const head = document.createElement('header'), headBody = document.createElement('div');
    const title = document.createElement('h2'), meta = document.createElement('div');
    title.textContent = 'Entry #' + item.id; meta.className = 'meta'; meta.textContent = [item.date,item.time,item.app,item.mode,item.state].join(' · ');
    headBody.append(title,meta); head.append(headBody);
    const actions = document.createElement('div'); actions.className = 'btn-row';
    [['copy-original','Copy original',true],['copy-corrected','Copy corrected',!!item.corrected],['undo','Undo correction',item.canUndo]].forEach(([action,label,enabled]) => {
      const button = document.createElement('button'); button.type = 'button'; button.className = 'btn compact'; button.dataset.history = action; button.textContent = label; button.disabled = !enabled; actions.append(button);
    });
    const doc = document.createElement('div'); doc.className = 'history-document';
    const originalLabel = document.createElement('div'); originalLabel.className = 'rule-label'; originalLabel.textContent = 'Complete original · sample record';
    const original = document.createElement('div'); original.className = 'prose'; original.style.marginTop = '15px'; original.textContent = item.original;
    doc.append(originalLabel,original);
    if (item.corrected) {
      const correctedLabel = document.createElement('div'); correctedLabel.className = 'rule-label'; correctedLabel.style.margin = '24px 0 12px'; correctedLabel.textContent = 'Corrected text';
      const corrected = document.createElement('div'); corrected.className = 'prose'; corrected.textContent = item.corrected; doc.append(correctedLabel,corrected);
    }
    const help = document.createElement('p'); help.className = 'helper'; help.style.marginTop = '12px'; help.textContent = 'Copy and undo are simulated. Real undo requires verifying the original target.';
    root.append(head,actions,doc,help);
  }
  function action(name) {
    if (['use-one','keep-one','edit-one','prev-change','next-change','protect-term','undo-all','copy-selected','copy-old','copy-new','copy-all','restore','accept','dismiss','menu-one'].includes(name)) { reviewAction(name); return; }
    if (name === 'save-edit') saveEdit();
    else if (name === 'cancel-edit') edit.classList.remove('open');
    else if (name === 'add-shortcut') editShortcut(-1);
    else if (name === 'save-shortcut') saveShortcut();
    else if (name === 'cancel-shortcut') $('#shortcut-editor').hidden = true;
    else if (name === 'add-mode') openConfig('mode');
    else if (name === 'add-template') openConfig('template');
    else if (name === 'save-config') saveConfig();
    else if (name === 'cancel-config') $('#config-sheet').classList.remove('open');
    else if (name === 'open-history' || name === 'tray-history') showView('history');
    else if (name === 'tray-review' || name === 'welcome-sample') showView('review');
    else if (name === 'tray-settings' || name === 'welcome-model' || name === 'welcome-backend') { showView('settings'); showSettings('model'); }
    else if (name === 'welcome-shortcuts') { showView('settings'); showSettings('shortcuts'); }
    else if (name === 'toggle-chat') showChat(!chatActive);
    else if (name === 'send-chat') sendChat();
    else if (name === 'clear-chat') { clearChat(); toast('Sample conversation cleared'); }
    else if (name === 'copy-chat') sampleCopy(chatTurns.at(-1)?.answer || '');
    else if (name === 'manage-templates') { showView('settings'); showSettings('writing'); }
    else if (name === 'pick-model') $('#model-file-picker').click();
    else if (name === 'pick-backend') $('#backend-file-picker').click();
    else if (name === 'pick-chat-model') $('#chat-model-picker').click();
    else if (name === 'probe-model') toast('Compatibility cannot be checked in this HTML sample');
    else if (name === 'tray-ready') {
      const loaded = $('#tray-lamp').classList.toggle('warn');
      $('#tray-status').textContent = loaded ? 'Stet · model not loaded' : 'Stet · model ready (illustrative)';
      if (!loaded) $('#tray-lamp').classList.remove('warn');
    }
    else if (name === 'toggle-clean') toggleCleanView();
    else if (name === 'edit-all') openFullEdit();
    else if (name === 'review-help') {
      if (compactReview) { $('#review-help-sheet').classList.add('open'); $('#review-help-sheet [data-action="close-review-help"]').focus(); }
      else toast('Review: click a changed word · Shift+F10 actions · Enter replace · Esc close');
    }
    else if (name === 'close-review-help') { $('#review-help-sheet').classList.remove('open'); $('.help-trigger')?.focus(); }
    else if (name === 'welcome-later') toast('Sample setup deferred. No app setting changed.');
    else toast('Illustrative control · no application setting or external file changed');
  }
  document.addEventListener('click', event => {
    const tab = event.target.closest('.tabs .tab');
    if (tab) { showView(tab.dataset.view); return; }
    const section = event.target.closest('.setting-link');
    if (section) { showSettings(section.dataset.settings); return; }
    const changed = event.target.closest('.change[data-change]');
    if (changed) {
      selectChange(Number(changed.dataset.change));
      if (compactReview) { const box = changed.getBoundingClientRect(); openMenu(box.left, box.bottom + 7); }
      else closeMenu();
      return;
    }
    const record = event.target.closest('[data-record]');
    if (record) { selectedRecord = Number(record.dataset.record); renderHistory(); return; }
    const shortcut = event.target.closest('[data-shortcut-edit]');
    if (shortcut) { editShortcut(Number(shortcut.dataset.shortcutEdit)); return; }
    const modeEdit = event.target.closest('[data-mode-edit]');
    if (modeEdit) { openConfig('mode', Number(modeEdit.dataset.modeEdit)); return; }
    const modeDelete = event.target.closest('[data-mode-delete]');
    if (modeDelete) {
      const index = Number(modeDelete.dataset.modeDelete), name = modes[index].name;
      if (shortcuts.some(item => item.strength === name)) { toast('This mode is assigned to a shortcut. Change that shortcut first.'); return; }
      modes.splice(index, 1); renderModes(); toast('Custom mode deleted from this sample'); return;
    }
    const templateEdit = event.target.closest('[data-template-edit]');
    if (templateEdit) { openConfig('template', Number(templateEdit.dataset.templateEdit)); return; }
    const templateMove = event.target.closest('[data-template-move]');
    if (templateMove) { const [indexText, direction] = templateMove.dataset.templateMove.split(':'), index = Number(indexText), target = direction === 'up' ? index - 1 : index + 1; [templates[index], templates[target]] = [templates[target], templates[index]]; renderTemplates(); return; }
    const templateDelete = event.target.closest('[data-template-delete]');
    if (templateDelete) { templates.splice(Number(templateDelete.dataset.templateDelete), 1); renderTemplates(); toast('Custom template deleted from this sample'); return; }
    const template = event.target.closest('[data-template]');
    if (template) {
      $$('.template-chip').forEach(node => node.classList.toggle('selected', node.dataset.template === template.dataset.template));
      simulateRegeneration(template.dataset.template); return;
    }
    const welcomeMode = event.target.closest('[data-welcome-mode]');
    if (welcomeMode) { $$('.mode-choice').forEach(node => node.classList.toggle('selected', node === welcomeMode)); $('#review-mode').value = welcomeMode.dataset.welcomeMode; toast(welcomeMode.dataset.welcomeMode + ' selected in this sample'); return; }
    const tray = event.target.closest('[data-tray]');
    if (tray) {
      if (modes.some(item => item.name === tray.dataset.tray)) { $('#review-mode').value = tray.dataset.tray; $$('.mode-choice').forEach(node => node.classList.toggle('selected', node.dataset.welcomeMode === tray.dataset.tray)); }
      if (templates.some(item => item.name === tray.dataset.tray)) $$('.template-chip').forEach(node => node.classList.toggle('selected', node.dataset.template === tray.dataset.tray));
      toast(tray.dataset.tray + ' · tray action is illustrative'); return;
    }
    const control = event.target.closest('[data-action]');
    if (control) { action(control.dataset.action); return; }
    const history = event.target.closest('[data-history]');
    if (history) {
      const item = records.find(value => value.id === selectedRecord);
      if (history.dataset.history === 'copy-original') sampleCopy(item.original);
      else if (history.dataset.history === 'copy-corrected' && item.corrected) sampleCopy(item.corrected);
      else if (history.dataset.history === 'undo' && item.canUndo) {
        item.canUndo = false; item.state = 'Undone'; renderHistory(); toast('Sample record marked undone · no app text changed');
      }
      return;
    }
    if (!event.target.closest('#context-menu')) closeMenu();
  });
  document.addEventListener('contextmenu', event => {
    const changed = event.target.closest('.change[data-change]');
    if (!changed) return;
    event.preventDefault(); selectChange(Number(changed.dataset.change)); openMenu(event.clientX,event.clientY);
  });
  document.addEventListener('keydown', event => {
    if (compactReview && $('#review-help-sheet').classList.contains('open')) {
      if (event.key === 'Escape') { event.preventDefault(); $('#review-help-sheet').classList.remove('open'); $('.help-trigger').focus(); }
      return;
    }
    if ($('#config-sheet').classList.contains('open')) {
      if (event.key === 'Escape') { event.preventDefault(); $('#config-sheet').classList.remove('open'); }
      else if (event.key === 'Enter' && !event.shiftKey && document.activeElement === $('#config-name')) { event.preventDefault(); saveConfig(); }
      return;
    }
    if (edit.classList.contains('open')) {
      if (event.key === 'Escape') { event.preventDefault(); edit.classList.remove('open'); }
      else if (event.key === 'Enter' && !event.shiftKey && document.activeElement === $('#edit-value')) { event.preventDefault(); saveEdit(); }
      return;
    }
    if (menu.classList.contains('open')) {
      if (event.key === 'Escape') { event.preventDefault(); closeMenu(); $$('.change[data-change]')[selected].focus(); }
      else if (['u','k','e'].includes(event.key.toLowerCase())) {
        event.preventDefault(); reviewAction({u:'use-one',k:'keep-one',e:'edit-one'}[event.key.toLowerCase()]);
      }
      return;
    }
    if (chatActive && event.key === 'Escape') { event.preventDefault(); showChat(false); return; }
    if (chatActive && event.key === 'Enter' && document.activeElement === $('#chat-input')) { event.preventDefault(); sendChat(); return; }
    if (event.ctrlKey && /^[1-6]$/.test(event.key) && $('#settings').classList.contains('active')) {
      event.preventDefault(); showSettings(['general','shortcuts','model','writing','chat','about'][Number(event.key)-1]); return;
    }
    if ($('#review').classList.contains('active') && !chatActive && event.key === 'Escape') { event.preventDefault(); reviewAction('dismiss'); return; }
    if ($('#review').classList.contains('active') && !chatActive && ((event.key === 'F10' && event.shiftKey) || event.key === 'ContextMenu')) {
      event.preventDefault(); const box = $$('.change[data-change]')[selected].getBoundingClientRect(); openMenu(box.left, box.bottom + 7); return;
    }
    const focused = document.activeElement;
    if (focused?.matches('input,textarea,select,summary') || (focused?.matches('button') && !focused.classList.contains('change'))) return;
    if ($('#review').classList.contains('active') && !chatActive) {
      if (['u','k','e'].includes(event.key.toLowerCase())) {
        event.preventDefault(); reviewAction({u:'use-one',k:'keep-one',e:'edit-one'}[event.key.toLowerCase()]); return;
      }
      if (event.key.toLowerCase() === 'd') {
        event.preventDefault(); toggleCleanView(); return;
      }
      if (event.key === 'ArrowRight' || (event.key === 'Tab' && !event.shiftKey)) {
        event.preventDefault(); selectChange((selected + 1) % changes.length); $$('.change[data-change]')[selected].focus(); return;
      }
      if (event.key === 'ArrowLeft' || (event.key === 'Tab' && event.shiftKey)) {
        event.preventDefault(); selectChange((selected - 1 + changes.length) % changes.length); $$('.change[data-change]')[selected].focus(); return;
      }
      if (event.key === 'Enter') {
        if (isStreaming) { event.preventDefault(); toast('Model is still streaming tokens…'); return; }
        event.preventDefault(); reviewAction('accept'); return;
      }
    }
  });
  $$('#history-search,#history-filter,#history-order').forEach(node => node.addEventListener('input', () => { historyPage = 0; renderHistory(); }));
  $('#history-clear').addEventListener('click', () => {
    $('#history-search').value = ''; $('#history-filter').value = 'all'; $('#history-order').value = 'newest'; historyPage = 0; renderHistory();
  });
  $('#history-prev').addEventListener('click', () => { historyPage--; renderHistory(); });
  $('#history-next').addEventListener('click', () => { historyPage++; renderHistory(); });
  $('#separate-chat-model').addEventListener('change', event => {
    const on = event.target.checked;
    ['#chat-model-path','#chat-model-browse','#chat-keep-loaded','#chat-idle','#chat-overrides'].forEach(selector => $(selector).disabled = !on);
    $('#chat-model-path').placeholder = on ? 'Choose a chat model' : 'Uses the correction model';
    if (!on) $('#chat-overrides').checked = false;
    $('#chat-override-fields').disabled = !on || !$('#chat-overrides').checked;
  });
  $('#chat-overrides').addEventListener('change', event => {
    $('#chat-override-fields').disabled = !event.target.checked;
    $('#chat-hardware-state').textContent = event.target.checked ? 'Custom chat model settings selected.' : 'Using shared settings from Model & backend.';
  });
  $('#chat-context-auto').addEventListener('change', event => { $('#chat-context-limit').disabled = event.target.checked; });
  $('#chat-mode').addEventListener('change', updateChatMode);
  $('#context-auto').addEventListener('change', event => { $('#model-context').disabled = event.target.checked; });
  $('#model-context').disabled = $('#context-auto').checked;
  [['model-file-picker','model-path'],['backend-file-picker','backend-path'],['chat-model-picker','chat-model-path']].forEach(([picker,target]) => {
    $('#' + picker).addEventListener('change', event => {
      const file = event.target.files?.[0];
      if (file) { $('#' + target).value = file.name; toast('Sample display only · ' + file.name + ' was not opened or loaded'); }
    });
  });
  $('#welcome-startup').addEventListener('change', event => { $('#run-at-startup').checked = event.target.checked; });
  $('#welcome-show').addEventListener('change', event => { $('#welcome-at-startup').checked = event.target.checked; });
  $('#tray-startup').addEventListener('change', event => { $('#run-at-startup').checked = event.target.checked; toast('Sample startup preference changed only on this page'); });
  $('#review-mode').addEventListener('change', event => toast(event.target.value + ' chosen for a future correction · current proof unchanged'));
  renderChanges(); renderShortcuts(); renderTemplates(); renderModes(); renderHistory(); updateChatMode();
  const preview = new URLSearchParams(window.location.search);
  const previewView = preview.get('view'), previewSection = preview.get('section');
  if (previewView && $('#' + CSS.escape(previewView))?.classList.contains('view')) showView(previewView);
  if (previewView === 'settings' && previewSection && $('#settings-' + CSS.escape(previewSection))) showSettings(previewSection);
  if (preview.get('chat') === '1' || preview.get('chat') === '2') {
    showView('review'); showChat(true);
    if (preview.get('chat') === '2') { $('#chat-input').value = 'What is this paragraph asking me to do?'; sendChat(); }
  }
  if (compactReview && preview.get('help') === '1') { showView('review'); $('#review-help-sheet').classList.add('open'); }
})();
