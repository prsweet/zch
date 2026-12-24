tell application "System Events" to set frontAppName to name of first application process whose frontmost is true
tell application "__APP__"
    if (count of windows) is 0 then make new document with properties {URL:"about:blank"}
    tell window 1 to set submitTab to make new tab with properties {URL:"__SUBMIT_URL__#__TAG__"}
    set tabLostPolls to 0
    set blockedPolls to 0
    set captchaAlerted to false
    repeat 120 times
        delay 2
        set foundTab to my findSubmitTab(submitTab, "__TAG__", "__CONTEST_PREFIX__", "__RESULTS_MARK__")
        if foundTab is missing value then
            set tabLostPolls to tabLostPolls + 1
            if tabLostPolls is greater than 9 then return "INTERRUPTED: __APP__ tab was closed"
        else
            set tabLostPolls to 0
            set submitTab to foundTab
            try
                set pageCheck to do JavaScript "(function(){
                    var isC = false;
                    if(document.title.indexOf('Just a moment')>-1 || document.title.indexOf('Attention Required')>-1) isC=true;
                    if(isC) return 'CAPTCHA';
                    if(document.querySelector('__READY_SELECTOR__')) return 'READY';
                    var t=((document.title||'')+' '+(document.body?document.body.textContent.slice(0,200):'')).toLowerCase();
                    if(document.readyState==='complete' && t.indexOf('403')>-1 && t.indexOf('forbidden')>-1) return 'BLOCKED';
                    return 'WAITING';
                })()" in submitTab
                if pageCheck is "READY" then exit repeat
                if pageCheck is "BLOCKED" then
                    set blockedPolls to blockedPolls + 1
                    if blockedPolls is greater than 2 then return "BLOCKED: Codeforces answered 403 Forbidden; nothing was submitted"
                else
                    set blockedPolls to 0
                end if
                if pageCheck is "CAPTCHA" then
                    if captchaAlerted is false then
                        set captchaAlerted to true
                        my alertCaptcha(submitTab)
                    end if
                end if
            on error errMsg
                if errMsg contains "not allowed" then return "ERROR: Enable 'Allow JavaScript from Apple Events' in __APP__"
            end try
        end if
    end repeat
    delay 0.5
    set baselineJS to read POSIX file "__BASELINE_JS_PATH__"
    set baseId to "0"
    try
        set baseId to (do JavaScript baselineJS in submitTab) as text
    end try
    set fillJS to read POSIX file "__FILL_JS_PATH__"
    set fillOK to false
    repeat 3 times
        try
            set submitResult to do JavaScript fillJS in submitTab
            set fillOK to true
            exit repeat
        on error errMsg
            if errMsg contains "not allowed" then return "ERROR: Enable 'Allow JavaScript from Apple Events' in __APP__"
            delay 2
        end try
    end repeat
    if fillOK is false then return "INTERRUPTED: __APP__ tab was closed"
    if submitResult does not start with "SUBMITTED" then return submitResult
    delay 4
    repeat 5 times
        set curURL to ""
        try
            set curURL to URL of submitTab
        end try
        if curURL contains "__RESULTS_MARK__" then exit repeat
        set pageMark to ""
        try
            set pageMark to do JavaScript "(function(){ if (document.readyState !== 'complete') return 'PENDING'; return document.querySelector('.alert-success, .alert-danger, .notice') ? 'DONE' : 'QUIET'; })()" in submitTab
        end try
        if pageMark is "DONE" then
            set URL of submitTab to "__RESULTS_URL__"
            delay 2
            exit repeat
        end if
        delay 2
    end repeat
    log "submitted · waiting for the verdict"
    set resultJS to read POSIX file "__RESULT_JS_PATH__"
    set subId to ""
    set resultInfo to "UNKNOWN: Timed out"
    set resCaptchaAlerted to false
    set blockedPolls to 0
    repeat 120 times
        set foundTab to my findSubmitTab(submitTab, "__TAG__", "__CONTEST_PREFIX__", "__RESULTS_MARK__")
        if foundTab is missing value then
            set tabLostPolls to tabLostPolls + 1
            if tabLostPolls is greater than 9 then return "INTERRUPTED: __APP__ tab was closed"
            delay 2
        else
            set tabLostPolls to 0
            set submitTab to foundTab
            set rawInfo to "|WAIT"
            try
                set rawInfo to (do JavaScript ("var ZCH_ID='" & subId & "'; var ZCH_BASE='" & baseId & "';" & resultJS) in submitTab) as text
            end try
            -- The script answers "<submission id>|<state>"; keep the id.
            set barPos to offset of "|" in rawInfo
            if barPos is 0 then
                set resultInfo to rawInfo
            else
                if barPos > 1 then set subId to text 1 thru (barPos - 1) of rawInfo
                if barPos < (length of rawInfo) then
                    set resultInfo to text (barPos + 1) thru -1 of rawInfo
                else
                    set resultInfo to "WAIT"
                end if
            end if

            if resultInfo is "CAPTCHA" or resultInfo is "CAPTCHA_FETCH" then
                if resCaptchaAlerted is false then
                    set resCaptchaAlerted to true
                    -- The challenge came from the background fetch: show it in the tab.
                    if resultInfo is "CAPTCHA_FETCH" then set URL of submitTab to "__RESULTS_URL__"
                    my alertCaptcha(submitTab)
                end if
                log "CAPTCHA: Waiting for you to solve it..."
            else
                log resultInfo
                set resCaptchaAlerted to false
            end if

            if resultInfo starts with "RESULT:" or resultInfo starts with "REJECTED:" then exit repeat
            if resultInfo starts with "BLOCKED:" then
                set blockedPolls to blockedPolls + 1
                if blockedPolls is greater than 4 then
                    set resultInfo to "BLOCKED: Codeforces answered " & (text 10 thru -1 of resultInfo) & "; check the verdict on the site"
                    exit repeat
                end if
            else
                set blockedPolls to 0
            end if
            delay 2
        end if
    end repeat
    if resultInfo starts with "BLOCKED:" then
        -- Leave the tab open: it is where the verdict can still be read.
    else
        if resultInfo does not start with "RESULT:" and resultInfo does not start with "REJECTED:" then
            set resultInfo to "TIMED OUT: the judge did not answer (last state: " & resultInfo & ")"
        end if
        try
            close submitTab
        end try
    end if
end tell
try
    tell application frontAppName to activate
end try
return resultInfo

on findSubmitTab(theTab, wantedTag, contestPrefix, resultsMark)
    tell application "__APP__"
        try
            set u to URL of theTab
            if u contains wantedTag then return theTab
            if u starts with contestPrefix and u contains resultsMark then return theTab
        end try
        repeat with w in windows
            try
                repeat with t in tabs of w
                    try
                        if (URL of t) contains wantedTag then return t
                    end try
                end repeat
            end try
        end repeat
        set fallback to missing value
        repeat with w in windows
            try
                repeat with t in tabs of w
                    try
                        set u to URL of t
                        if u starts with contestPrefix then
                            if u contains resultsMark then return t
                            if fallback is missing value then set fallback to t
                        end if
                    end try
                end repeat
            end try
        end repeat
        if fallback is not missing value then return fallback
    end tell
    return missing value
end findSubmitTab

on alertCaptcha(theTab)
    tell application "__APP__"
        try
            set targetURL to URL of theTab
            set targetIndex to index of theTab
            repeat with w in windows
                try
                    repeat with t in tabs of w
                        try
                            if (URL of t) is targetURL and (index of t) is targetIndex then
                                set current tab of w to t
                                try
                                    set index of w to 1
                                end try
                                exit repeat
                            end if
                        end try
                    end repeat
                end try
            end repeat
        end try
        activate
    end tell
    try
        display notification "Solve the CAPTCHA to continue this submission." with title "__APP__ CAPTCHA" sound name "Ping"
    end try
    log "CAPTCHA: Please solve the CAPTCHA in __APP__..."
end alertCaptcha
