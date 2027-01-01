document.querySelectorAll('.editor-task').forEach((task) => {
  const frequency = task.querySelector('.task-frequency');
  const count = task.querySelector('.frequency-count');
  const picker = task.querySelector('.weekday-picker');
  const hiddenDays = task.querySelector('.weekday-values');
  const choices = [...task.querySelectorAll('.weekday-choice')];

  function sync(clearDays) {
    if (clearDays) {
      choices.forEach((choice) => {
        choice.checked = false;
      });
    }
    count.hidden = frequency.value !== 'timesPerMonth';
    picker.hidden = frequency.value !== 'daysOfWeek';
    hiddenDays.value = choices
      .filter((choice) => choice.checked)
      .map((choice) => choice.value)
      .join(',');
  }

  frequency.addEventListener('change', () => sync(true));
  choices.forEach((choice) => {
    choice.addEventListener('change', () => sync(false));
  });
  sync(false);
});
