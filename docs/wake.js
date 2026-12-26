const timer = document.getElementById('timer');
timer.onclick = () => {
  timer.disabled = true;
  const end = Date.now() + 151000;
  function tick() {
    const left = Math.ceil((end - Date.now()) / 1000);
    if (left <= 0) {
      timer.textContent = 'Ready · send the Venue task';
      return;
    }
    timer.textContent = 'Wait ' + Math.floor(left / 60) + ':' + String(left % 60).padStart(2, '0');
    setTimeout(tick, 1000);
  }
  tick();
};
